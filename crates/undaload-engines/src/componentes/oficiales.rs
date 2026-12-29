use super::*;

/// Las versiones que trae escritas la app. La lista firmada puede llevar otras más nuevas.
pub(super) const CLAMAV_VERSION: &str = "1.5.5";
pub(super) const SIETE_ZIP_VERSION: &str = "26.06";
pub(super) const DENO_VERSION: &str = "2.9.10";
pub(super) const FFMPEG_VERSION: &str = "9.1";

/// Versión mínima real de `clamscan`/`freshclam` en ClamAV 1.5.5 (`otool -l`: `minos 14.8`).
pub const MIN_CLAMAV: VersionMac = VersionMac::nueva(14, 8, 0);
/// Versión mínima real de `mpv` v0.41.0 en Apple Silicon (`otool -l`: `minos 14.0`).
pub const MIN_MPV_ARM64: VersionMac = VersionMac::nueva(14, 0, 0);
/// Versión mínima real de `mpv` v0.42.0 en Mac Intel (`otool -l`: `minos 15.0`).
pub const MIN_MPV_INTEL: VersionMac = VersionMac::nueva(15, 0, 0);

pub(super) fn sistema_por_defecto() -> SistemaMac {
    SistemaMac::detectar()
        .unwrap_or_else(|| SistemaMac::nuevo(VersionMac::nueva(15, 0, 0), Arquitectura::actual()))
}

/// Elige el paquete oficial de ClamAV 1.5.5 si `sistema` cumple su `minos` (`14.8`).
///
/// # Errors
/// Si la versión de macOS es inferior a `14.8`.
pub fn seleccionar_clamav(sistema: SistemaMac) -> std::result::Result<ArtefactoOficial, String> {
    if !sistema.admite(MIN_CLAMAV, false) {
        return Err(format!(
            "El antivirus (ClamAV 1.5.5) necesita macOS {MIN_CLAMAV} o posterior y este Mac tiene macOS {}.",
            sistema.version
        ));
    }
    Ok(ArtefactoOficial {
        nombre: "clamav-1.5.5.macos.universal.pkg".to_string(),
        url: "https://github.com/Cisco-Talos/clamav/releases/download/clamav-1.5.5/clamav-1.5.5.macos.universal.pkg".to_string(),
        bytes: 153_556_707,
        sha256: "b69eecbfc4eba394d7ee44b07abe9d0215801c14819465876b6e5c739205fb51".to_string(),
        licencia: "GPL-2.0-only (binario externo)".to_string(),
        verificar_firma_pkg: true,
    })
}

/// 7-Zip 26.06 oficial para `sistema`: un solo programa de un mega. Mira lo que llevan las imágenes de disco
/// sin montarlas; ClamAV las da por buenas sin haberlas abierto.
#[must_use]
pub fn seleccionar_7zz(sistema: SistemaMac) -> ArtefactoOficial {
    let (nombre, bytes, sha256) = if sistema.arquitectura.es_arm64() {
        (
            "7z2606-mac.tar.xz",
            965_712,
            "b6f17920b4240940461dac8ef4009891881ac44d2a5ead625ede2ec8472185dd",
        )
    } else {
        (
            "7z2606-mac-x64.tar.xz",
            1_025_228,
            "3af68b124052da7fc2a246c96b0bea6a68bfee389baa788f4cead1a133445586",
        )
    };
    ArtefactoOficial {
        nombre: nombre.to_string(),
        url: format!("https://github.com/ip7z/7zip/releases/download/26.06/{nombre}"),
        bytes,
        sha256: sha256.to_string(),
        licencia: "LGPL-2.1-or-later con la restricción de unRAR (binario externo)".to_string(),
        verificar_firma_pkg: false,
    }
}

/// Paquete oficial de ClamAV 1.5.5 universal para macOS (Cisco-Talos GitHub Releases).
#[must_use]
pub fn artefacto_clamav_oficial() -> ArtefactoOficial {
    ArtefactoOficial {
        nombre: "clamav-1.5.5.macos.universal.pkg".to_string(),
        url: "https://github.com/Cisco-Talos/clamav/releases/download/clamav-1.5.5/clamav-1.5.5.macos.universal.pkg".to_string(),
        bytes: 153_556_707,
        sha256: "b69eecbfc4eba394d7ee44b07abe9d0215801c14819465876b6e5c739205fb51".to_string(),
        licencia: "GPL-2.0-only (binario externo)".to_string(),
        verificar_firma_pkg: true,
    }
}

/// Elige la compilación oficial de mpv que funciona en `sistema`, comprobando el `minos` real de
/// cada ejecutable (`otool -l`).
///
/// - Apple Silicon `>= 27.2`: `v0.42.0-macos-27-arm` (`minos 27.2`)
/// - Apple Silicon `>= 26.0`: `v0.42.0-macos-26-arm` (`minos 26.0`)
/// - Apple Silicon `>= 15.0`: `v0.42.0-macos-15-arm` (`minos 15.0`)
/// - Apple Silicon `>= 14.0`: `v0.41.0-macos-14-arm` (`minos 14.0`)
/// - Intel `>= 15.0`: `v0.42.0-macos-15-intel` (`minos 15.0`)
///
/// # Errors
/// Si no hay ningún paquete oficial publicado para esa versión de macOS y arquitectura.
pub fn seleccionar_mpv(sistema: SistemaMac) -> std::result::Result<ArtefactoOficial, String> {
    let v = sistema.version;
    if sistema.arquitectura.es_arm64() {
        if v >= VersionMac::nueva(27, 2, 0) {
            return Ok(ArtefactoOficial {
                nombre: "mpv-v0.42.0-macos-27-arm.zip".to_string(),
                url: "https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-macos-27-arm.zip".to_string(),
                bytes: 47_876_256,
                sha256: "87c7af5d908eb85217899b57d9a24cc9f5316daa93bb6b4a494a34cea25330b7".to_string(),
                licencia: "GPL-3.0-or-later (binario externo)".to_string(),
                verificar_firma_pkg: false,
            });
        }
        if v >= VersionMac::nueva(26, 0, 0) {
            return Ok(ArtefactoOficial {
                nombre: "mpv-v0.42.0-macos-26-arm.zip".to_string(),
                url: "https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-macos-26-arm.zip".to_string(),
                bytes: 48_315_731,
                sha256: "81bffbda01d69eec566ee3f576a2d0089447ba4b21dece3954f08109d5435ce1".to_string(),
                licencia: "GPL-3.0-or-later (binario externo)".to_string(),
                verificar_firma_pkg: false,
            });
        }
        if v >= VersionMac::nueva(15, 0, 0) {
            return Ok(ArtefactoOficial {
                nombre: "mpv-v0.42.0-macos-15-arm.zip".to_string(),
                url: "https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-macos-15-arm.zip".to_string(),
                bytes: 48_835_385,
                sha256: "be1b8d2445e6880860869c080b8710dee189721f1fa4689840db6a2c10d7be69".to_string(),
                licencia: "GPL-3.0-or-later (binario externo)".to_string(),
                verificar_firma_pkg: false,
            });
        }
        if v >= MIN_MPV_ARM64 {
            return Ok(ArtefactoOficial {
                nombre: "mpv-v0.41.0-macos-14-arm.zip".to_string(),
                url: "https://github.com/mpv-player/mpv/releases/download/v0.41.0/mpv-v0.41.0-macos-14-arm.zip".to_string(),
                bytes: 43_693_888,
                sha256: "5c96f9b21355fc0a11d2e2161ad65f33031070e9fb3f6bd9865fb459b94587e6".to_string(),
                licencia: "GPL-3.0-or-later (binario externo)".to_string(),
                verificar_firma_pkg: false,
            });
        }
        return Err(format!(
            "El reproductor integrado necesita macOS {MIN_MPV_ARM64} o posterior en Apple Silicon y este Mac tiene macOS {v}."
        ));
    }
    if v >= MIN_MPV_INTEL {
        return Ok(ArtefactoOficial {
            nombre: "mpv-v0.42.0-macos-15-intel.zip".to_string(),
            url: "https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-macos-15-intel.zip".to_string(),
            bytes: 53_343_668,
            sha256: "2d2f34350ff844b6014c35f21ca142937275e19c0c673150a8564fcd2f3bfa14".to_string(),
            licencia: "GPL-3.0-or-later (binario externo)".to_string(),
            verificar_firma_pkg: false,
        });
    }
    Err(format!(
        "El reproductor integrado necesita macOS {MIN_MPV_INTEL} o posterior en Mac Intel y este Mac tiene macOS {v}."
    ))
}

/// Compilación oficial de mpv para el Mac actual (`mpv-player/mpv` GitHub Releases).
#[must_use]
pub fn artefacto_mpv_oficial() -> ArtefactoOficial {
    seleccionar_mpv(sistema_por_defecto()).unwrap_or_else(|_| ArtefactoOficial {
        nombre: "mpv-v0.41.0-macos-14-arm.zip".to_string(),
        url: "https://github.com/mpv-player/mpv/releases/download/v0.41.0/mpv-v0.41.0-macos-14-arm.zip".to_string(),
        bytes: 43_693_888,
        sha256: "5c96f9b21355fc0a11d2e2161ad65f33031070e9fb3f6bd9865fb459b94587e6".to_string(),
        licencia: "GPL-3.0-or-later (binario externo)".to_string(),
        verificar_firma_pkg: false,
    })
}

/// Comprueba si un componente tiene paquete oficial ejecutable en `sistema`.
#[must_use]
pub fn motivo_incompatible(componente: Componente, sistema: SistemaMac) -> Option<String> {
    match componente {
        Componente::Antivirus => seleccionar_clamav(sistema).err(),
        Componente::Firmas => (!sistema.admite(MIN_CLAMAV, false)).then(|| {
            format!(
                "La lista de virus necesita el antivirus, que pide macOS {MIN_CLAMAV} o posterior, y este Mac tiene macOS {}.",
                sistema.version
            )
        }),
        Componente::Reproductor => seleccionar_mpv(sistema).err(),
        Componente::Ojos => ojos::seleccionar(sistema).err(),
        Componente::Amule
        | Componente::Extractor
        | Componente::Javascript
        | Componente::Conversor
        | Componente::Medidor
        | Componente::Galerias
        | Componente::Manos
        | Componente::Apuntes
        | Componente::I2p => None,
    }
}

/// Artefacto oficial de aMule 3.2.0 para macOS.
#[must_use]
pub fn artefacto_amule_oficial() -> ArtefactoOficial {
    let paquete = amuled::dmg_de_fabrica();
    ArtefactoOficial {
        nombre: "aMule-3.2.0-macOS-universal2.dmg".to_string(),
        url: paquete.url,
        bytes: paquete.bytes,
        sha256: paquete.sha256,
        licencia: "GPL-2.0-or-later (binario externo)".to_string(),
        verificar_firma_pkg: false,
    }
}

/// Lo que se descarga la primera vez que hace falta lo de vídeo, sin contar lo que diga `esta`.
#[must_use]
pub fn bytes_de_video(esta: impl Fn(Componente) -> bool) -> u64 {
    [
        (Componente::Extractor, artefacto_ytdlp_oficial()),
        (Componente::Javascript, artefacto_deno_oficial()),
        (Componente::Conversor, artefacto_ffmpeg_oficial()),
        (Componente::Medidor, artefacto_ffprobe_oficial()),
    ]
    .iter()
    .filter(|(componente, _)| !esta(*componente))
    .map(|(_, a)| a.bytes)
    .sum()
}

/// yt-dlp oficial para macOS, en carpeta: arranca antes que el ejecutable único.
#[must_use]
pub fn artefacto_ytdlp_oficial() -> ArtefactoOficial {
    ArtefactoOficial {
        nombre: YTDLP_PAQUETE.to_string(),
        url: format!("{YTDLP_PUBLICACIONES}/download/{YTDLP_VERSION}/{YTDLP_PAQUETE}"),
        bytes: 55_660_414,
        sha256: "29148ce37b511c90c7df1972b0c42746b20eef22dfc307224a1364ca3b5e1991".to_string(),
        licencia: "Unlicense, con componentes GPL-3.0-or-later (binario externo)".to_string(),
        verificar_firma_pkg: false,
    }
}

/// Deno 2.9.10 oficial para `sistema` (`minos 12.0`, firmado por `2H4KBF436B` en ambas arquitecturas).
#[must_use]
pub fn seleccionar_deno(sistema: SistemaMac) -> ArtefactoOficial {
    if sistema.arquitectura.es_arm64() {
        ArtefactoOficial {
            nombre: "deno-aarch64-apple-darwin.zip".to_string(),
            url: "https://github.com/denoland/deno/releases/download/v2.9.10/deno-aarch64-apple-darwin.zip"
                .to_string(),
            bytes: 39_611_127,
            sha256: "ca251cc3a3e5372d6e3e45fe897f618b85b810996d23397d5c07c2581e7d0b85".to_string(),
            licencia: "MIT (binario externo)".to_string(),
            verificar_firma_pkg: false,
        }
    } else {
        ArtefactoOficial {
            nombre: "deno-x86_64-apple-darwin.zip".to_string(),
            url: "https://github.com/denoland/deno/releases/download/v2.9.10/deno-x86_64-apple-darwin.zip"
                .to_string(),
            bytes: 44_117_220,
            sha256: "23cf3f22b41bed39eb3b417f75420125241a6813f82d2e13c582b3d7da54f26c".to_string(),
            licencia: "MIT (binario externo)".to_string(),
            verificar_firma_pkg: false,
        }
    }
}

/// Deno 2.9.10 oficial para la arquitectura del Mac actual.
#[must_use]
pub fn artefacto_deno_oficial() -> ArtefactoOficial {
    seleccionar_deno(sistema_por_defecto())
}

/// ffmpeg 9.1 oficial para `sistema` (`minos 12.0`, firmado por `KU3N25YGLU` en ambas arquitecturas).
#[must_use]
pub fn seleccionar_ffmpeg(sistema: SistemaMac) -> ArtefactoOficial {
    if sistema.arquitectura.es_arm64() {
        ArtefactoOficial {
            nombre: "ffmpeg.zip".to_string(),
            url: "https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/ffmpeg.zip"
                .to_string(),
            bytes: 28_623_086,
            sha256: "1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1".to_string(),
            licencia: "GPL-3.0-or-later (binario externo)".to_string(),
            verificar_firma_pkg: false,
        }
    } else {
        ArtefactoOficial {
            nombre: "ffmpeg.zip".to_string(),
            url: "https://ffmpeg.martin-riedl.de/download/macos/amd64/1795212433_9.1/ffmpeg.zip"
                .to_string(),
            bytes: 34_064_287,
            sha256: "35b3d82cccc2c1d644d49d15f5e57eb913a08ef68f798042c90eecec62c51f1e".to_string(),
            licencia: "GPL-3.0-or-later (binario externo)".to_string(),
            verificar_firma_pkg: false,
        }
    }
}

/// ffmpeg 9.1 para el Mac actual, compilado y firmado por Martin Riedl.
#[must_use]
pub fn artefacto_ffmpeg_oficial() -> ArtefactoOficial {
    seleccionar_ffmpeg(sistema_por_defecto())
}

/// ffprobe de la misma compilación que [`seleccionar_ffmpeg`] y con la misma firma.
#[must_use]
pub fn seleccionar_ffprobe(sistema: SistemaMac) -> ArtefactoOficial {
    let (bytes, sha256) = if sistema.arquitectura.es_arm64() {
        (
            28_541_295,
            "6ef2df5f575042923a28537ab37adf936f28bf3e7b85de23a1447ed447ec1dbd",
        )
    } else {
        (
            33_959_464,
            "41ca7b7cba7992e33f1da3f1bf54db8ec103a4d387b1bfac3162062e8b1074ad",
        )
    };
    let ffmpeg = seleccionar_ffmpeg(sistema);
    ArtefactoOficial {
        nombre: "ffprobe.zip".to_string(),
        url: ffmpeg.url.replace("ffmpeg.zip", "ffprobe.zip"),
        bytes,
        sha256: sha256.to_string(),
        ..ffmpeg
    }
}

/// ffprobe 9.1 para el Mac actual, compilado y firmado por Martin Riedl.
#[must_use]
pub fn artefacto_ffprobe_oficial() -> ArtefactoOficial {
    seleccionar_ffprobe(sistema_por_defecto())
}
