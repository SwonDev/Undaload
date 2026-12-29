//! La clave de reserva: nace en este proceso y solo sale de él cifrada. No se guarda en el Llavero de este Mac, porque
//! está para cuando este Mac falte: con su archivo y su frase se recupera en cualquier otro.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use rune::credentials::Credentials;
use rune_update::packaging::manifest::{Ed25519Keypair, generate_keypair};
use rune_update::zeroize::Zeroizing;
use undaload_actualizar::leer_claves;

use crate::Resultado;

/// Menos letras se adivinan probando.
const FRASE_MINIMA: usize = 24;

/// La frase llega por la entrada: en la línea de órdenes la vería cualquier programa.
pub(crate) fn frase() -> Resultado<Zeroizing<String>> {
    let mut texto = Zeroizing::new(String::new());
    std::io::stdin()
        .read_to_string(&mut texto)
        .map_err(|e| format!("la frase: {e}"))?;
    let frase = Zeroizing::new(texto.trim().to_owned());
    if frase.len() < FRASE_MINIMA {
        return Err(format!(
            "la frase tiene que llegar por la entrada y tener {FRASE_MINIMA} letras o más"
        ));
    }
    Ok(frase)
}

/// Crea la clave, la deja cifrada en `cifrada` y apunta la pública en `claves`. La pública solo se apunta cuando el
/// archivo se ha vuelto a abrir con la misma frase: apuntar una que no se puede recuperar sería no tener reserva.
pub(crate) fn crear(claves: &Path, cifrada: &Path, frase: &str) -> Resultado {
    let texto = fs::read_to_string(claves).map_err(|e| format!("{}: {e}", claves.display()))?;
    leer_claves(&texto).ok_or("no se entienden las claves públicas que ya hay")?;
    if cifrada.exists() {
        return Err(format!(
            "ya hay una reserva en {}: no se pisa",
            cifrada.display()
        ));
    }
    let par = generate_keypair().map_err(|e| e.to_string())?;
    let cuerpo = openssl(&["-e"], frase, par.secret_key())?;
    fs::write(cifrada, &*cuerpo).map_err(|e| format!("{}: {e}", cifrada.display()))?;
    if abrir(cifrada, frase)?.public_key != par.public_key {
        return Err("la reserva no se abre con su propia frase".to_owned());
    }
    let publica = par.public_key_hex();
    fs::write(claves, format!("{texto}# reserva\n{publica}\n"))
        .map_err(|e| format!("{}: {e}", claves.display()))?;
    println!(
        "Reserva creada y cifrada en {}. Pública: {publica}",
        cifrada.display()
    );
    Ok(())
}

/// En el Mac nuevo: abre la cifrada y la guarda en su Llavero, si es una de las que acepta la app.
pub(crate) fn recuperar(
    llavero: &Credentials,
    servicio: &str,
    claves: &Path,
    cifrada: &Path,
    frase: &str,
) -> Resultado {
    let texto = fs::read_to_string(claves).map_err(|e| format!("{}: {e}", claves.display()))?;
    let publicas = leer_claves(&texto).ok_or("no se entienden las claves públicas")?;
    let par = abrir(cifrada, frase)?;
    if !publicas.contains(&par.public_key) {
        return Err("esa reserva no es de las que acepta la app".to_owned());
    }
    llavero
        .write_account(servicio, "reserva", par.secret_key())
        .map_err(|e| format!("Llavero: {e}"))?;
    println!(
        "Reserva recuperada en el Llavero. Pública: {}",
        par.public_key_hex()
    );
    Ok(())
}

fn abrir(cifrada: &Path, frase: &str) -> Resultado<Ed25519Keypair> {
    let cuerpo = fs::read(cifrada).map_err(|e| format!("{}: {e}", cifrada.display()))?;
    let secreta = openssl(&["-d"], frase, &cuerpo)?;
    let secreta: [u8; 32] = secreta
        .as_slice()
        .try_into()
        .map_err(|_| "la frase no es esa o el archivo está dañado")?;
    Ok(Ed25519Keypair::from_secret(Zeroizing::new(secreta)))
}

/// El `openssl` de macOS, para poder abrirla también sin esta herramienta:
/// `openssl enc -d -aes-256-cbc -pbkdf2 -iter 600000 -in ARCHIVO`.
fn openssl(modo: &[&str], frase: &str, entrada: &[u8]) -> Resultado<Zeroizing<Vec<u8>>> {
    let mut proceso = Command::new("/usr/bin/openssl")
        .arg("enc")
        .args(modo)
        .args(["-aes-256-cbc", "-pbkdf2", "-iter", "600000"])
        .args(["-pass", "env:UNDALOAD_FRASE"])
        .env("UNDALOAD_FRASE", frase)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("openssl: {e}"))?;
    let mut tubo = proceso.stdin.take().ok_or("openssl: sin entrada")?;
    tubo.write_all(entrada)
        .map_err(|e| format!("openssl: {e}"))?;
    drop(tubo);
    let fin = proceso
        .wait_with_output()
        .map_err(|e| format!("openssl: {e}"))?;
    let salida = Zeroizing::new(fin.stdout);
    if !fin.status.success() {
        return Err("la frase no es esa o el archivo está dañado".to_owned());
    }
    Ok(salida)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const FRASE: &str = "una frase de mentira para probar";

    #[test]
    fn se_recupera_en_otro_mac_y_en_claro_no_queda_en_ningun_sitio() {
        let carpeta = std::env::temp_dir().join(format!("undaload-reserva-{}", std::process::id()));
        let _ = fs::remove_dir_all(&carpeta);
        fs::create_dir_all(&carpeta).expect("carpeta");
        let (claves, cifrada) = (carpeta.join("claves.txt"), carpeta.join("reserva.cifrada"));
        fs::write(&claves, "# nada\n").expect("claves");
        crear(&claves, &cifrada, FRASE).expect("se crea");
        let publicas = leer_claves(&fs::read_to_string(&claves).expect("claves")).expect("claves");
        assert_eq!(publicas.len(), 1);
        assert!(crear(&claves, &cifrada, FRASE).is_err(), "no se pisa");

        let otro = Credentials::memory();
        assert!(
            recuperar(
                &otro,
                "app",
                &claves,
                &cifrada,
                "otra frase cualquiera, larga"
            )
            .is_err()
        );
        assert!(
            otro.read_account("app", "reserva")
                .expect("llavero")
                .is_none()
        );
        recuperar(&otro, "app", &claves, &cifrada, FRASE).expect("se recupera");
        let guardada = otro
            .read_account("app", "reserva")
            .expect("llavero")
            .expect("está");
        let secreta: [u8; 32] = guardada.secret().try_into().expect("32");
        for archivo in fs::read_dir(&carpeta).expect("carpeta").flatten() {
            let dentro = fs::read(archivo.path()).expect("archivo");
            assert!(!dentro.windows(32).any(|v| v == secreta), "{archivo:?}");
        }
        let par = Ed25519Keypair::from_secret(Zeroizing::new(secreta));
        assert_eq!(par.public_key, publicas[0]);

        // Una que no conoce la app no entra.
        fs::write(&claves, format!("{}\n", "11".repeat(32))).expect("claves");
        assert!(recuperar(&Credentials::memory(), "app", &claves, &cifrada, FRASE).is_err());
        let _ = fs::remove_dir_all(carpeta);
    }
}
