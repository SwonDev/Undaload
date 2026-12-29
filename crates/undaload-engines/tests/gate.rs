//! Integración del gate de verificación pre-instalación: pipeline completo
//! cuarentena → hash → caché → scan local → política por tipo → decisión, con fixtures en
//! disco.

use undaload_encierro as _;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use undaload_engines::escaneo_local::{EscaneoClamscan, EscaneoLocal};
use undaload_engines::gate::{Decision, Gate, Propuesta};
use undaload_engines::store::{Store, VeredictoMalware};

/// Carpeta única por test (scratch del temp del sistema, borrada en teardown).
fn carpeta(nombre: &str) -> PathBuf {
    let carpeta = std::env::temp_dir().join(format!(
        "undaload-engines-gate-{nombre}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&carpeta);
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    carpeta
}

fn escribir(ruta: &PathBuf, contenido: &[u8]) {
    std::fs::write(ruta, contenido).expect("write");
}

/// Cabecera PE real mínima: MZ (`4D 5A 90 00`), `e_lfanew = 0x80` en `0x3C` y `PE\0\0` en `0x80`.
fn pe_real() -> Vec<u8> {
    let mut pe = vec![0u8; 0x90];
    pe[0..4].copy_from_slice(&[0x4D, 0x5A, 0x90, 0x00]);
    pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe
}

/// Escaneo local con `clamscan` falso que siempre responde OK (exit 0), independiente del
/// ClamAV instalado en la máquina.
fn escaneo_limpio(carpeta: &Path) -> EscaneoLocal {
    let bin = carpeta.join("clamscan-limpio");
    std::fs::write(
        &bin,
        "#!/bin/sh\nfor arg in \"$@\"; do ult=\"$arg\"; done\necho \"$ult: OK\"\nexit 0\n",
    )
    .expect("clamscan falso");
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    EscaneoLocal::nuevo()
        .con_clamscan(EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja())
}

/// Escaneo local con `clamscan` falso que detecta malware (exit 1 + `FOUND`).
fn escaneo_infectado(carpeta: &Path, firma: &str) -> EscaneoLocal {
    let bin = carpeta.join("clamscan-infectado");
    std::fs::write(
        &bin,
        format!("#!/bin/sh\nfor arg in \"$@\"; do ult=\"$arg\"; done\necho \"$ult: {firma} FOUND\"\nexit 1\n"),
    )
    .expect("clamscan falso");
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    EscaneoLocal::nuevo()
        .con_clamscan(EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja())
}

#[tokio::test]
async fn gate_limpio_instala_y_cachea() {
    let carpeta = carpeta("limpio");
    let archivo = carpeta.join("nota.txt");
    escribir(
        &archivo,
        b"Sintel 2010 BLURAY 1080p -- contenido inofensivo\x0a",
    );
    let gate = Gate::nueva(
        Store::en_memoria().expect("store"),
        carpeta.join("quarantine"),
    )
    .con_escaneo(escaneo_limpio(&carpeta));
    let reporte = gate
        .verificar(&archivo, None, None)
        .await
        .expect("verificar");
    assert_eq!(reporte.veredicto, VeredictoMalware::Limpio);
    assert_eq!(reporte.decision, Decision::Instalar);
    assert!(reporte.fuentes.contains(&"yara".to_string()));
    assert!(reporte.fuentes.contains(&"clamscan".to_string()));
    assert!(!reporte.parcial);
    assert_eq!(reporte.sha256.len(), 64);
    // Caché de veredictos por SHA-256: la segunda llamada no vuelve a escanear.
    let cache = gate
        .store()
        .leer_cache(&reporte.sha256)
        .expect("leer_cache")
        .expect("cache");
    assert_eq!(cache.veredicto, VeredictoMalware::Limpio);
    std::fs::remove_dir_all(&carpeta).expect("teardown");
}

#[tokio::test]
async fn gate_bait_ejecutable_malware_y_cuarentena() {
    let carpeta = carpeta("bait");
    let archivo_exe = carpeta.join("bait.exe");
    escribir(&archivo_exe, &pe_real());
    // Sin clamscan real, un ejecutable Windows es riesgo (Desconocido / PedirMasScan), no limpio.
    let gate_sin_clam = Gate::nueva(
        Store::en_memoria().expect("store"),
        carpeta.join("quarantine"),
    )
    .con_escaneo(
        EscaneoLocal::nuevo().con_clamscan(EscaneoClamscan::nueva("undaload-no-existe-xyz")),
    );
    let reporte_exe = gate_sin_clam
        .verificar(&archivo_exe, Some("infohash-exe"), None)
        .await
        .expect("verificar exe");
    assert_eq!(reporte_exe.veredicto, VeredictoMalware::Desconocido);
    assert_eq!(reporte_exe.decision, Decision::PedirMasScan);

    // Vídeo disfrazado con cabecera PE real: sí es Malware / Cuarentena y persiste veredicto.
    let archivo_disfraz = carpeta.join("pelicula.mkv");
    escribir(&archivo_disfraz, &pe_real());
    let gate = Gate::nueva(
        Store::en_memoria().expect("store"),
        carpeta.join("quarantine"),
    )
    .con_escaneo(escaneo_limpio(&carpeta));
    let reporte = gate
        .verificar(&archivo_disfraz, Some("infohash-bait"), None)
        .await
        .expect("verificar");
    assert_eq!(reporte.veredicto, VeredictoMalware::Malware);
    assert_eq!(reporte.decision, Decision::Cuarentena);
    // Veredicto persistido en el store (tabla `veredictos`).
    let veredictos = gate
        .store()
        .veredictos("infohash-bait")
        .expect("veredictos");
    assert_eq!(veredictos.len(), 1);
    assert_eq!(veredictos[0].archivo, "pelicula.mkv");
    assert_eq!(veredictos[0].resultado, VeredictoMalware::Malware);
    std::fs::remove_dir_all(&carpeta).expect("teardown");
}

#[tokio::test]
async fn gate_propuesta_del_modelo_solo_escala() {
    let carpeta = carpeta("propuesta");
    let limpio = carpeta.join("nota.txt");
    escribir(&limpio, b"Sintel 2010\x0a");
    let cuarentena = carpeta.join("bait.exe");
    escribir(&cuarentena, &pe_real());
    let gate_limpio = Gate::nueva(
        Store::en_memoria().expect("store"),
        carpeta.join("quarantine"),
    )
    .con_escaneo(escaneo_limpio(&carpeta));
    // Propuesta Cuarentena sobre un limpio: el gate acepta la escalada.
    let escalada = gate_limpio
        .verificar(&limpio, None, Some(Propuesta::Cuarentena))
        .await
        .expect("verificar");
    assert_eq!(escalada.veredicto, VeredictoMalware::Limpio);
    assert_eq!(escalada.decision, Decision::Cuarentena);
    // Propuesta Permitir sobre un malware detectado: no degrada (anti-jailbreak del asistente).
    let gate_infectado = Gate::nueva(
        Store::en_memoria().expect("store"),
        carpeta.join("quarantine"),
    )
    .con_escaneo(escaneo_infectado(&carpeta, "Win.Test.Fake"));
    let degradada = gate_infectado
        .verificar(&cuarentena, None, Some(Propuesta::Permitir))
        .await
        .expect("verificar");
    assert_eq!(degradada.veredicto, VeredictoMalware::Malware);
    assert_eq!(degradada.decision, Decision::Cuarentena);
    std::fs::remove_dir_all(&carpeta).expect("teardown");
}

#[tokio::test]
async fn gate_media_anomala_pide_mas_scan() {
    let carpeta = carpeta("media");
    let anonalo = carpeta.join("pelicula.mkv");
    escribir(&anonalo, b"chat noir disfrazado de mkv\x0a");
    let canonico = carpeta.join("pelicula2.mkv");
    // EBML (MKV/WebM) al inicio: cabecera conocida, sin anomalía.
    escribir(
        &canonico,
        b"\x1a\x45\xdf\xa3\x01\x00\x00\x00\x00\x00\x00\x00",
    );
    let gate = Gate::nueva(
        Store::en_memoria().expect("store"),
        carpeta.join("quarantine"),
    )
    .con_escaneo(escaneo_limpio(&carpeta));
    let anomalo = gate
        .verificar(&anonalo, None, None)
        .await
        .expect("verificar");
    assert_eq!(anomalo.veredicto, VeredictoMalware::Limpio);
    assert_eq!(anomalo.decision, Decision::PedirMasScan);
    assert!(!anomalo.notas.is_empty());
    let canonico = gate
        .verificar(&canonico, None, None)
        .await
        .expect("verificar");
    assert_eq!(canonico.decision, Decision::Instalar);
    std::fs::remove_dir_all(&carpeta).expect("teardown");
}
