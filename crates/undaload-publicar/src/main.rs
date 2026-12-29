//! Lo que `scripts/publicar.sh` no puede hacer con órdenes de macOS: crear la clave, hacer el paquete y
//! firmar el manifiesto. No sube nada.
//!
//! La clave privada nace aquí, se guarda en el Llavero y de ahí solo sale para firmar: ni se enseña, ni se
//! escribe en un archivo, ni se pasa por la línea de órdenes, que otros programas pueden ver.

#![forbid(unsafe_code)]

mod estreno;
mod piezas;
mod reserva;

#[cfg(test)]
use undaload_encierro as _;

use std::fs::{self, File};
use std::path::Path;
use std::process::ExitCode;

use rune::credentials::Credentials;
use rune_update::packaging::manifest::{
    Ed25519Keypair, ManifestBuildInput, TargetArtifactInput, build_and_sign_manifest,
    generate_keypair, sha256_reader,
};
use rune_update::tar_zst::pack::{PackOptions, pack_dir};
use rune_update::zeroize::Zeroizing;
use undaload_actualizar::{
    APLICACION, CANAL, MANIFIESTO, Origen, PIEZA, aceptaria, leer_claves, notas, secuencia,
};

const LLAVERO: &str = "es.undaload.publicar";
/// La clave de la lista de piezas es otra: se usa a menudo, y con ella no se puede firmar la app.
const LLAVERO_PIEZAS: &str = "es.undaload.piezas";
const USO: &str = "Uso:
  undaload-publicar crear-clave principal|reserva CLAVES.txt
  undaload-publicar crear-reserva app|piezas CLAVES.txt CIFRADA   (la frase, por la entrada)
  undaload-publicar recuperar app|piezas CLAVES.txt CIFRADA       (la frase, por la entrada)
  undaload-publicar empaquetar CARPETA_CON_LA_APP PAQUETE
  undaload-publicar firmar VERSION PLATAFORMA PAQUETE CARPETA
  undaload-publicar notas VERSION
  undaload-publicar comprobar
  undaload-publicar cuanto-baja
  undaload-publicar piezas crear-clave principal|reserva CLAVES.txt
  undaload-publicar piezas preparar CARPETA [--ya] [PIEZA…]
  undaload-publicar piezas primera CARPETA
  undaload-publicar piezas retirar CARPETA PIEZA VERSION
  undaload-publicar piezas firmar CARPETA";

type Resultado<T = ()> = Result<T, String>;

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let argumentos: Vec<&str> = argumentos.iter().map(String::as_str).collect();
    let hecho = match argumentos.as_slice() {
        ["crear-clave", cual @ ("principal" | "reserva"), claves] => {
            crear_clave(&Credentials::system(), LLAVERO, cual, Path::new(claves))
        }
        ["crear-reserva", "app" | "piezas", claves, cifrada] => reserva::frase()
            .and_then(|frase| reserva::crear(Path::new(claves), Path::new(cifrada), &frase)),
        ["recuperar", cual @ ("app" | "piezas"), claves, cifrada] => {
            reserva::frase().and_then(|frase| {
                let servicio = if *cual == "app" {
                    LLAVERO
                } else {
                    LLAVERO_PIEZAS
                };
                let (claves, cifrada) = (Path::new(claves), Path::new(cifrada));
                reserva::recuperar(&Credentials::system(), servicio, claves, cifrada, &frase)
            })
        }
        ["empaquetar", carpeta, paquete] => empaquetar(Path::new(carpeta), Path::new(paquete)),
        ["firmar", version, plataforma, paquete, carpeta] => origen().and_then(|origen| {
            let clave = clave_de_firmar(&Credentials::system(), LLAVERO, &origen.claves)?;
            let paquete = Path::new(paquete);
            let manifiesto = firmar(&origen, &clave, version, plataforma, paquete)?;
            // Lo mismo que hará la app de quien ya la tenga.
            if aceptaria(&origen, &manifiesto, "0.0.0")?.as_deref() != Some(version) {
                return Err("la app no aceptaría este manifiesto".to_owned());
            }
            let destino = Path::new(carpeta).join(MANIFIESTO);
            fs::write(&destino, manifiesto).map_err(|e| format!("{}: {e}", destino.display()))
        }),
        ["notas", version] => notas(version)
            .map(|notas| print!("{notas}"))
            .ok_or_else(|| format!("faltan las tres novedades de la {version} en novedades.json")),
        ["comprobar"] => origen().and_then(|origen| {
            clave_de_firmar(&Credentials::system(), LLAVERO, &origen.claves).map(|_| ())
        }),
        ["cuanto-baja"] => {
            println!("{}", estreno::cuanto_baja());
            Ok(())
        }
        ["piezas", resto @ ..] => de_piezas(resto),
        _ => Err(USO.to_owned()),
    };
    match hecho {
        Ok(()) => ExitCode::SUCCESS,
        Err(motivo) => {
            eprintln!("undaload-publicar: {motivo}");
            ExitCode::FAILURE
        }
    }
}

fn de_piezas(orden: &[&str]) -> Resultado {
    match orden {
        ["crear-clave", cual @ ("principal" | "reserva"), claves] => {
            let llavero = Credentials::system();
            crear_clave(&llavero, LLAVERO_PIEZAS, cual, Path::new(claves))
        }
        ["preparar", carpeta, resto @ ..] => {
            let ya = resto.contains(&"--ya");
            let solo = resto.iter().filter(|r| **r != "--ya").map(|r| pieza(r));
            let hay = piezas::preparar(
                Path::new(carpeta),
                &solo.collect::<Resultado<Vec<_>>>()?,
                ya,
            )?;
            if !hay {
                println!("No hay nada nuevo que publicar.");
            }
            Ok(())
        }
        ["primera", carpeta] => piezas::primera(Path::new(carpeta)),
        ["retirar", carpeta, cual, version] => {
            piezas::retirar(Path::new(carpeta), pieza(cual)?, version)
        }
        ["firmar", carpeta] => {
            let publicas = leer_claves(undaload_engines::piezas::CLAVES)
                .filter(|c| !c.is_empty())
                .ok_or("faltan las claves de la lista: `scripts/piezas-nuevas.sh --crear-clave`")?;
            con_reserva(&publicas)?;
            let clave = clave_de_firmar(&Credentials::system(), LLAVERO_PIEZAS, &publicas)?;
            piezas::firmar(Path::new(carpeta), clave.secret_key(), &publicas)
        }
        _ => Err(USO.to_owned()),
    }
}

fn pieza(id: &str) -> Resultado<undaload_engines::piezas::Pieza> {
    undaload_engines::piezas::Pieza::de_id(id).ok_or_else(|| format!("no hay ninguna pieza «{id}»"))
}

fn origen() -> Resultado<Origen> {
    let origen = Origen::oficial().ok_or_else(|| {
        "falta el repositorio (REPOSITORIO en origen.rs) o la clave (--crear-clave)".to_owned()
    })?;
    con_reserva(&origen.claves)?;
    Ok(origen)
}

/// Con una sola clave, si se pierde, quien tenga la app no vuelve a ponerse al día.
fn con_reserva(claves: &[[u8; 32]]) -> Resultado {
    if claves.iter().any(|c| *c != claves[0]) {
        return Ok(());
    }
    Err(
        "falta la clave de reserva: en otro Mac, `--crear-clave reserva`, y trae aquí su línea de claves.txt"
            .to_owned(),
    )
}

/// Crea una clave que no existía, la guarda en el Llavero y apunta la pública donde la lee la app.
fn crear_clave(llavero: &Credentials, servicio: &str, cual: &str, claves: &Path) -> Resultado {
    let texto = fs::read_to_string(claves).map_err(|e| format!("{}: {e}", claves.display()))?;
    leer_claves(&texto).ok_or("no se entienden las claves públicas que ya hay")?;
    let error = |e: rune::credentials::CredentialError| format!("Llavero: {e}");
    if llavero
        .read_account(servicio, cual)
        .map_err(error)?
        .is_some()
    {
        return Err(format!(
            "la clave {cual} ya está en el Llavero: con otra, quien tenga la app no se pondría al día"
        ));
    }
    let par = generate_keypair().map_err(|e| e.to_string())?;
    llavero
        .write_account(servicio, cual, par.secret_key())
        .map_err(error)?;
    let publica = par.public_key_hex();
    fs::write(claves, format!("{texto}# {cual}\n{publica}\n"))
        .map_err(|e| format!("{}: {e}", claves.display()))?;
    println!("Clave {cual} creada en el Llavero. Pública: {publica}");
    Ok(())
}

/// La primera del Llavero que la app vaya a aceptar.
fn clave_de_firmar(
    llavero: &Credentials,
    servicio: &str,
    publicas: &[[u8; 32]],
) -> Resultado<Ed25519Keypair> {
    for cual in ["principal", "reserva"] {
        let Some(guardada) = llavero
            .read_account(servicio, cual)
            .map_err(|e| format!("Llavero: {e}"))?
        else {
            continue;
        };
        let secreta: [u8; 32] = guardada
            .secret()
            .try_into()
            .map_err(|_| format!("la clave {cual} del Llavero está dañada"))?;
        let par = Ed25519Keypair::from_secret(Zeroizing::new(secreta));
        if publicas.contains(&par.public_key) {
            return Ok(par);
        }
    }
    Err("en el Llavero no está la clave privada de ninguna de las que acepta la app".to_owned())
}

fn empaquetar(carpeta: &Path, paquete: &Path) -> Resultado {
    pack_dir(carpeta, paquete, &PackOptions::default())
        .map(drop)
        .map_err(|e| e.to_string())
}

fn firmar(
    origen: &Origen,
    clave: &Ed25519Keypair,
    version: &str,
    plataforma: &str,
    paquete: &Path,
) -> Resultado<String> {
    let sequence = secuencia(version).ok_or("la versión tiene que ser mayor.menor.parche")?;
    let archivo = paquete
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("el paquete no tiene nombre")?;
    let mut contenido = File::open(paquete).map_err(|e| format!("{}: {e}", paquete.display()))?;
    let (size, checksum) = sha256_reader(&mut contenido).map_err(|e| e.to_string())?;
    let entrada = ManifestBuildInput {
        app: APLICACION.to_owned(),
        artifact: PIEZA.to_owned(),
        channel: CANAL.to_owned(),
        sequence,
        version: version.to_owned(),
        rollout_percent: 100,
        required: false,
        // No van firmadas y la app no las lee: las suyas las lleva dentro.
        notes: None,
        targets: vec![TargetArtifactInput {
            target_key: plataforma.to_owned(),
            url: origen.paquete(version, archivo),
            size,
            checksum,
            patches: Vec::new(),
        }],
    };
    build_and_sign_manifest(&entrada, Some(clave.secret_key())).map_err(|e| e.to_string())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lo_que_se_firma_lo_acepta_la_app() {
        let carpeta = std::env::temp_dir().join(format!("undaload-firmar-{}", std::process::id()));
        fs::create_dir_all(carpeta.join("dentro/Undaload.app")).expect("carpeta");
        fs::write(carpeta.join("dentro/Undaload.app/a"), "contenido").expect("archivo");
        let paquete = carpeta.join("Undaload.tar.zst");
        empaquetar(&carpeta.join("dentro"), &paquete).expect("paquete");
        let par = generate_keypair().expect("clave");
        let origen = Origen {
            manifiesto: "https://github.com/a/b/releases/latest/download/undaload.json".into(),
            paquetes: "https://github.com/a/b/releases/download/".into(),
            claves: vec![par.public_key],
            aplicacion: APLICACION.to_owned(),
        };
        let hecho = |v: &str| firmar(&origen, &par, v, "darwin-aarch64", &paquete);
        let manifiesto = hecho("1.2.3").expect("manifiesto");
        let en = |actual: &str| aceptaria(&origen, &manifiesto, actual);
        assert_eq!(en("1.2.2"), Ok(Some("1.2.3".to_owned())));
        assert_eq!(en("1.2.3"), Ok(None));
        assert!(!manifiesto.contains("notes"));
        assert!(hecho("1.2").is_err());
        let _ = fs::remove_dir_all(carpeta);
    }

    #[test]
    fn la_clave_se_crea_una_vez_y_solo_se_ve_la_publica() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-publicar-{}", std::process::id()));
        fs::create_dir_all(&carpeta).expect("carpeta");
        let claves = carpeta.join("claves.txt");
        fs::write(&claves, "# nada todavía\n").expect("claves");
        let llavero = Credentials::memory();
        crear_clave(&llavero, LLAVERO, "principal", &claves).expect("principal");
        crear_clave(&llavero, LLAVERO, "reserva", &claves).expect("reserva");
        assert!(crear_clave(&llavero, LLAVERO, "principal", &claves).is_err());
        let publicas = leer_claves(&fs::read_to_string(&claves).expect("claves")).expect("claves");
        assert_eq!(publicas.len(), 2);
        assert!(con_reserva(&publicas).is_ok());
        for faltan in [&publicas[..0], &publicas[..1], &[publicas[0]; 2]] {
            assert!(con_reserva(faltan).is_err(), "{}", faltan.len());
        }
        let en_uso = |p: &[[u8; 32]]| clave_de_firmar(&llavero, LLAVERO, p).map(|c| c.public_key);
        assert_eq!(en_uso(&publicas), Ok(publicas[0]));
        // Retirada la principal, firma la de reserva.
        assert_eq!(en_uso(&publicas[1..]), Ok(publicas[1]));
        assert!(en_uso(&[[7; 32]]).is_err());
        let _ = fs::remove_dir_all(carpeta);
    }
}
