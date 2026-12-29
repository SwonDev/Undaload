use super::*;
use crate::salud::{codigo_en, se_arregla_esperando};

pub(super) const FALLO_DRM: &str = "Tiene protección de copia (DRM) y no se puede descargar";

/// Traduce lo que dice `yt-dlp` al fallar.
const SOLO_EN_SU_WEB: &str = "La página pide comprobar tu edad, y eso solo se hace en su web";
/// Lo que se dice de un vídeo que su web ha borrado o retirado.
pub const YA_NO_ESTA: &str = "Este vídeo ya no está: lo han quitado de su web";
/// Lo mismo, cuando lo dice `yt-dlp` y puede ser también una lista o un canal.
const BORRADO: &str = "Ya no existe: se ha borrado";
/// Sin saber por qué: no se inventa la causa.
const SIN_LEER: &str = "No se pudo leer el vídeo";
/// La página existe, pero no da el vídeo a quien lo pide.
const NO_DEJA: &str = "La página no deja descargar este vídeo";
/// Lo que da como clave de lo cifrado no es una.
const CLAVE_MALA: &str = "Su web ha dado una clave que no abre este vídeo";
const POR_LEY: &str = "Su web no puede darlo por motivos legales";
/// Lo que llevan las páginas de un vídeo retirado que contestan como si estuviera.
/// De los demás ya lo dice `yt-dlp`, o contestan que no existe.
const RETIRADO: [&str; 2] = ["id=\"deletedfile\"", "id=\"videoClosed\""];
const UN_ROBOT: &str = "La página pide demostrar que no eres un robot, así que ahora no se puede descargar. Suele pasarse solo al rato";
/// Lo mismo, a quien lo que quería era verlo.
const AL_VERLO: [(&str, &str); 4] = [
    (
        UN_ROBOT,
        "La página pide demostrar que no eres un robot, así que ahora no se puede ver aquí. Suele pasarse solo al rato",
    ),
    (
        FALLO_DRM,
        "Tiene protección de copia (DRM) y no se puede ver aquí",
    ),
    (NO_DEJA, "La página no deja ver aquí este vídeo"),
    (
        "La página no deja descargar este vídeo (error 403)",
        "La página no deja ver aquí este vídeo (error 403)",
    ),
];

/// El mismo fallo, hablando de verlo y no de descargarlo.
pub(super) fn al_verlo(dicho: String) -> String {
    let suyo = AL_VERLO.iter().find(|(antes, _)| *antes == dicho);
    suyo.map_or(dicho, |(_, ahora)| (*ahora).to_owned())
}

/// ¿Es algo que solo se arregla en su web? Volver a intentarlo desde aquí daría lo mismo.
#[must_use]
pub fn hay_que_ir_a_su_web(fallo: &str) -> bool {
    /// Lo que no ha cambiado de una versión a otra: también se pregunta por lo que se apuntó con las de antes.
    const PIDE_UNA_PERSONA: &str = "La página pide demostrar que no eres un robot";
    [SOLO_EN_SU_WEB, PIDE_UNA_PERSONA]
        .iter()
        .any(|f| fallo.starts_with(f))
}

/// ¿Lo ha quitado su web? Volver a pedirlo daría lo mismo.
#[must_use]
pub fn ya_no_esta(fallo: &str) -> bool {
    [YA_NO_ESTA, BORRADO].iter().any(|f| fallo.starts_with(f))
}

/// ¿Dice esa página que su vídeo está retirado?
pub(super) fn esta_retirado(pagina: &str) -> bool {
    RETIRADO.iter().any(|marca| pagina.contains(marca))
}

/// Lo que se guardó con la versión que le echaba la culpa a la página.
pub(super) fn sin_culpar(fallo: String) -> String {
    if fallo.starts_with(SIN_LEER) {
        SIN_LEER.to_owned()
    } else {
        fallo
    }
}

pub(super) fn explicar(errores: &str) -> Fallo {
    explicar_en(errores, None)
}

pub(super) fn explicar_en(errores: &str, carpeta: Option<&Path>) -> Fallo {
    let linea = errores
        .lines()
        .rev()
        .find(|l| l.starts_with("ERROR:"))
        .unwrap_or("");
    let culpa = Culpa::de(linea);
    let minusculas = linea.to_lowercase();
    let dice = |frases: &[&str]| frases.iter().any(|f| minusculas.contains(f));
    // Clasificación común de fallos de disco, volumen, permisos y red antes de culpar a la página.
    let causa = CausaFallo::clasificar_texto(linea, carpeta);
    if causa.es_de_disco() {
        return Fallo::reintentable(causa, causa.mensaje_usuario(carpeta));
    }
    let codigo = codigo_en(linea).filter(|_| minusculas.contains("http error"));
    // Lo que se arregla esperando, antes que nada: «Service Unavailable» no dice nada del vídeo.
    let de_paso = codigo.is_some_and(se_arregla_esperando)
        || ["tunnel connection failed: 502", "too many requests"]
            .iter()
            .any(|f| minusculas.contains(f));
    if de_paso {
        return Fallo {
            suyo: true,
            culpa,
            ..Fallo::de_red(linea)
        };
    }
    if minusculas.contains("initialization fragment found after media fragments") {
        return Fallo {
            con_ffmpeg: Some(Duration::ZERO),
            ..Fallo::definitivo(SIN_LEER)
        };
    }
    // De lo más concreto a lo más general: «sign in» también aparece en los vídeos privados.
    let casos: [(&[&str], &str); 16] = [
        (&["drm"], FALLO_DRM),
        (&["incorrect aes key"], CLAVE_MALA),
        (
            &["tunnel connection failed: 403"],
            "Esa página lleva a una dirección de una red local o privada",
        ),
        (
            &["private video", "is private", "private playlist"],
            PRIVADO,
        ),
        (&["not a bot", "captcha"], UN_ROBOT),
        (
            &[
                "in your country",
                "your location",
                "geo restrict",
                "geo-restrict",
            ],
            "No está disponible en tu país",
        ),
        (
            &[
                "live event will begin",
                "premieres in",
                "not currently live",
            ],
            "Todavía no se ha emitido",
        ),
        (
            &["age verification", "age-verification", "verify your age"],
            SOLO_EN_SU_WEB,
        ),
        (&["members-only", "join this channel"], DE_SOCIOS),
        (
            &[
                "log in",
                "login",
                "logged-in",
                "logged in",
                "sign in",
                "registered users",
                "--cookies",
                "confirm your age",
                "http error 401",
            ],
            PIDE_CUENTA,
        ),
        (&["http error 451"], POR_LEY),
        (
            &[
                "removed",
                "terminated",
                "deleted",
                "no longer available",
                "does not exist",
                "error 404",
                "error 410",
            ],
            BORRADO,
        ),
        (
            &["requested format is not available"],
            "No hay ninguna versión con esa calidad",
        ),
        (
            &[
                "unavailable",
                "not available in this",
                "isn't available",
                "is not available.",
            ],
            "El vídeo no está disponible",
        ),
        (
            &[
                "no suitable extractor",
                "unsupported url",
                "no suitable infoextractor",
            ],
            "Undaload no sabe descargar vídeos de esa página",
        ),
        (
            &["postprocessing:", "ffmpeg"],
            "No se pudieron unir el vídeo y el audio",
        ),
    ];
    if let Some((_, texto)) = casos.iter().find(|(frases, _)| dice(frases)) {
        return Fallo {
            suyo: true,
            culpa,
            por_empezar: aun_no_empieza(linea),
            ..Fallo::definitivo(*texto)
        };
    }
    if causa.es_de_red() {
        return Fallo {
            culpa,
            ..Fallo::de_red(linea)
        };
    }
    let dicho = match codigo {
        Some(403) => format!("{NO_DEJA} (error 403)"),
        Some(codigo) => format!("La página ha contestado con un error {codigo}"),
        None => SIN_LEER.to_owned(),
    };
    Fallo {
        rotura: true,
        suyo: true,
        culpa,
        sin_datos: minusculas.contains("unable to extract"),
        ..Fallo::definitivo(dicho)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_apunto_una_version_de_antes_se_sigue_entendiendo() {
        for fallo in [
            UN_ROBOT,
            "La página pide demostrar que no eres un robot, así que ahora no se puede bajar",
            "La página pide demostrar que no eres un robot, así que ahora no se puede descargar",
            SOLO_EN_SU_WEB,
        ] {
            assert!(hay_que_ir_a_su_web(fallo), "{fallo}");
        }
        assert!(!hay_que_ir_a_su_web(FALLO_DRM));
    }

    #[test]
    fn a_quien_queria_verlo_no_se_le_habla_de_descargarlo() {
        for dicho in [
            "ERROR: [youtube] a: Sign in to confirm you’re not a bot. Use --cookies",
            "ERROR: [x] a: This video is DRM protected",
            "ERROR: [x] a: Unable to download webpage: HTTP Error 403: Forbidden",
        ] {
            let texto = al_verlo(explicar(dicho).texto);
            assert!(texto.contains("ver aquí"), "{texto}");
            assert!(!texto.contains("descargar"), "{texto}");
        }
        let robot = al_verlo(UN_ROBOT.to_owned());
        assert!(robot.ends_with("Suele pasarse solo al rato"));
        assert!(hay_que_ir_a_su_web(&robot), "se sigue ofreciendo su web");
        assert_eq!(al_verlo(BORRADO.to_owned()), BORRADO);
    }
}
