//! Dolby Vision perfil 5. Sus colores solo se entienden con los datos de cada escena, que van dentro del vídeo; mpv, al
//! pintar para otra app, no los aplica. Aquí se le pone delante un filtro que sí: libplacebo, que ya viene con él, lo deja
//! en HDR10 y lo demás sigue igual, sea MP4 o MKV.
//!
//! Se decide con el archivo abierto y antes de descodificar nada: no llega a verse ni un fotograma con los colores mal.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::mpv::Mpv;

/// El momento de mpv en el que se sabe qué trae el archivo y aún no se ha elegido nada.
const AL_SABERLO: &str = "on_preloaded";
const ETIQUETA: &str = "@dolby";
/// Quién le da Vulkan a la tarjeta gráfica del Mac: lo deja la app junto a la libmpv.
const VULKAN: &str = "vulkan.json";

/// Cómo se descodifica lo demás, y lo del perfil 5: bajando cada imagen de la tarjeta con sus datos, que por la vía
/// directa se pierden. Si el chip no puede, las dos siguen por programa.
pub(crate) const DESCODIFICA: &str = "auto-safe";
const DESCODIFICA_DOLBY: &str = "auto-copy-safe";

/// Lo ancho que puede salir del filtro, de más a menos. A pantalla completa casi no se nota, y una imagen que falta, sí.
/// Entero, el proceso del reproductor ocupa unos 1.100 MB; a 2.560, 820, y a 1.920, 700. Sin filtro son 635.
const ANCHOS: [Option<u32>; 3] = [None, Some(2_560), Some(1_920)];
/// Antes de bajar la imagen de la tarjeta, la estrecha ella: si lo hiciera el filtro, llegaría entera y no se ahorraría
/// memoria. Al hacerlo, macOS deja en la escala de la tele los niveles, que en el perfil 5 van en la completa; `scale` los
/// devuelve a la suya. Con otro mpv u otro FFmpeg hay que volver a mirarlo, que los colores dependen de ello.
const EN_LA_TARJETA: &str = "hwdownload,format=p010le,scale=in_range=tv:out_range=pc,format=p010le";
/// El de una vista previa.
const PEQUENO: u32 = 960;
/// Hasta donde llega el filtro sin perder imágenes: 4K a 30. Lo que pasa de ahí se ve sin él y se dice.
const PUNTOS_POR_SEGUNDO: f64 = 3_840.0 * 2_160.0 * 31.0;
/// El interruptor. Apagado, se ven sin sus colores y se dice.
const CON_FILTRO: bool = true;
/// Lo que va delante y detrás del filtro para que dentro el tiempo no vuelva atrás. Al saltar, al descodificador puede
/// quedarle por dar una imagen de antes (FFmpeg lo arregló en c707d0ca31, y la que llevamos es anterior): el filtro la
/// recibía la primera y no soltaba nada hasta volver a llegar a ese segundo. Cada vez que retrocede se suma un millón de
/// segundos (los tiempos van en millonésimas) y a la salida se quita. Los mil de más son para los que empiezan bajo cero.
/// Menos de un cuarto de segundo no es un salto: son imágenes que el vídeo trae desordenadas, y el filtro ya las ordena.
const ADELANTE: &str = "setpts='0*st(1,ld(1)+lt(PTS,ld(0)-25e4))+0*st(0,PTS)+PTS+1e9+ld(1)*1e12'";
const COMO_ESTABA: &str = "setpts='mod(PTS,1e12)-1e9'";

/// Se pone el filtro a los que lo piden.
#[derive(Debug, Default)]
pub(crate) struct Dolby {
    /// Fotogramas sueltos para la vista previa: pequeños, que se piden muchos.
    pequeno: bool,
    estado: Mutex<Estado>,
}

#[derive(Debug, Default)]
struct Estado {
    /// Este Mac no ha podido con el filtro: se ven sin él, y se dice.
    no_puede: bool,
    /// Con qué ancho está puesto, por su lugar en [`ANCHOS`].
    puesto: Option<usize>,
    /// La tarjeta no descodifica este: se estrecha en el filtro.
    sin_tarjeta: bool,
    ritmo: Ritmo,
}

/// Si se pierden imágenes de seguido. Alguna suelta la pierde cualquiera, y al saltar también.
#[derive(Debug, Default)]
struct Ritmo {
    desde: Option<(Instant, u64)>,
    malos: u8,
}

impl Ritmo {
    /// Cada cuánto se echa la cuenta, cuántas son muchas en ese rato y cuántos ratos malos seguidos bastan.
    const RATO: Duration = Duration::from_secs(2);
    const MUCHAS: u64 = 3;
    const SEGUIDOS: u8 = 2;

    /// Lleva perdidas esas. Dice si no se llega.
    fn no_llega(&mut self, ahora: Instant, perdidas: u64) -> bool {
        let Some((desde, habia)) = self.desde else {
            self.desde = Some((ahora, perdidas));
            return false;
        };
        if ahora.duration_since(desde) < Self::RATO {
            return false;
        }
        self.desde = Some((ahora, perdidas));
        self.malos = if perdidas.saturating_sub(habia) >= Self::MUCHAS {
            self.malos + 1
        } else {
            0
        };
        self.malos >= Self::SEGUIDOS
    }
}

impl Dolby {
    pub fn nuevo(pequeno: bool) -> Self {
        Self {
            pequeno,
            ..Self::default()
        }
    }

    /// Dónde está Vulkan. Va antes de cargar mpv, y de que haya otros hilos.
    pub fn preparar(biblioteca: &Path) {
        let suyo = biblioteca.with_file_name(VULKAN);
        // SAFETY: es lo primero que hace el proceso y aún no tiene más hilos.
        unsafe { std::env::set_var("VK_DRIVER_FILES", suyo) };
    }

    pub fn avisarse(mpv: &Mpv) -> Result<(), String> {
        mpv.enganchar(AL_SABERLO)
    }

    fn estado(&self) -> MutexGuard<'_, Estado> {
        self.estado.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Se ha abierto un archivo y mpv espera. Le pone el filtro, o se lo quita si era del anterior.
    pub fn al_saberlo(&self, mpv: &Mpv) {
        let mut e = self.estado();
        (e.ritmo, e.sin_tarjeta) = (Ritmo::default(), false);
        let pista = del_cinco(&mpv.leer("track-list").unwrap_or_default());
        match pista.filter(|p| !e.no_puede && le_toca(p, CON_FILTRO)) {
            Some(_) => {
                let memoria = undaload_engines::despierto::memoria_del_mac();
                self.poner(mpv, &mut e, por_donde_empieza(memoria));
            }
            None if e.puesto.is_some() => quitar(mpv, &mut e),
            None => {}
        }
    }

    fn poner(&self, mpv: &Mpv, e: &mut Estado, cual: usize) {
        let ancho = if self.pequeno {
            Some(PEQUENO)
        } else {
            ANCHOS[cual]
        };
        let en_la_tarjeta = ancho.is_some() && !self.pequeno && !e.sin_tarjeta;
        let (como, filtro) = if en_la_tarjeta {
            (DESCODIFICA, filtro_estrechando_antes(ancho))
        } else {
            (DESCODIFICA_DOLBY, filtro(ancho))
        };
        let hecho = mpv
            .poner("hwdec", como)
            .and_then(|()| mpv.ordenar_ya(&["vf", "add", &filtro]));
        if hecho.is_ok() {
            e.puesto = Some(cual);
        }
    }

    /// Mientras se ve. Si se pierden imágenes de seguido, se pintan menos puntos, que imágenes no pueden faltar; y si ni
    /// con los menos se llega, se quita. Dice si lo ha quitado: desde ahí se ve sin sus colores. El siguiente vídeo lo
    /// vuelve a probar, que lo que estorbaba puede haber acabado.
    pub fn vigilar(&self, mpv: &Mpv) -> bool {
        let mut e = self.estado();
        let Some(cual) = e.puesto.filter(|_| !self.pequeno) else {
            return false;
        };
        // Estrechar en la tarjeta pide que la imagen esté en ella. Si no, el filtro no haría nada y no se diría.
        if ANCHOS[cual].is_some()
            && !e.sin_tarjeta
            && mpv.leer("hwdec-current").as_deref() == Some("no")
        {
            e.sin_tarjeta = true;
            self.poner(mpv, &mut e, cual);
            return false;
        }
        let perdidas = mpv.leer("frame-drop-count").and_then(|n| n.parse().ok());
        if e.ritmo
            .no_llega(Instant::now(), perdidas.unwrap_or_default())
        {
            e.ritmo = Ritmo::default();
            match mas_estrecho(cual) {
                Some(otro) => self.poner(mpv, &mut e, otro),
                None => {
                    quitar(mpv, &mut e);
                    return true;
                }
            }
        }
        false
    }

    /// Se ha saltado, o se ha parado: lo que se pierda ahí no cuenta.
    pub fn al_saltar(&self) {
        self.estado().ritmo = Ritmo::default();
    }

    /// No se ha podido abrir. Si llevaba el filtro, se quita y dice que se pruebe otra vez.
    pub fn otra_vez_sin_el(&self, mpv: &Mpv) -> bool {
        let mut e = self.estado();
        if e.puesto.is_none() {
            return false;
        }
        e.no_puede = true;
        quitar(mpv, &mut e);
        true
    }

    /// Lo que se ve es del perfil 5 y va sin sus colores.
    pub fn sin_sus_colores(&self, mpv: &Mpv) -> bool {
        self.estado().puesto.is_none()
            && mpv
                .leer("track-list")
                .is_some_and(|p| del_cinco(&p).is_some())
    }
}

fn quitar(mpv: &Mpv, e: &mut Estado) {
    let _ = mpv.ordenar_ya(&["vf", "remove", ETIQUETA]);
    let _ = mpv.poner("hwdec", DESCODIFICA);
    e.puesto = None;
}

/// El ancho que va después de ese en [`ANCHOS`], si queda alguno.
fn mas_estrecho(cual: usize) -> Option<usize> {
    Some(cual + 1).filter(|otro| *otro < ANCHOS.len())
}

/// Con qué ancho se abre, por su lugar en [`ANCHOS`]: con poca memoria, ya por el más estrecho. Sin saberla, entero.
fn por_donde_empieza(memoria: Option<u64>) -> usize {
    if memoria.is_some_and(|m| m <= undaload_engines::despierto::POCA_MEMORIA) {
        ANCHOS.len() - 1
    } else {
        0
    }
}

/// Si a esa imagen se le pone el filtro.
fn le_toca(pista: &Value, con_filtro: bool) -> bool {
    con_filtro && llega(pista)
}

/// Si el filtro puede con ella, por lo que mide y las imágenes que da por segundo.
fn llega(pista: &Value) -> bool {
    let numero = |que: &str| pista[que].as_f64().unwrap_or_default();
    let puntos = numero("demux-w") * numero("demux-h") * numero("demux-fps");
    puntos <= PUNTOS_POR_SEGUNDO
}

/// La imagen que se va a ver, si es del perfil 5. Los demás llevan debajo un HDR normal, y no pasan por aquí.
fn del_cinco(pistas: &str) -> Option<Value> {
    let Ok(Value::Array(todas)) = serde_json::from_str(pistas) else {
        return None;
    };
    let mut de_video = todas
        .into_iter()
        .filter(|p| p["type"] == "video" && p["albumart"] != true)
        .collect::<Vec<_>>();
    let cual = de_video.iter().position(|p| p["selected"] == true);
    if de_video.is_empty() {
        return None;
    }
    Some(de_video.swap_remove(cual.unwrap_or(0))).filter(|p| p["dolby-vision-profile"] == 5)
}

/// El mismo, con la imagen ya estrecha cuando sale de la tarjeta.
fn filtro_estrechando_antes(ancho: Option<u32>) -> String {
    let entero = filtro(None);
    ancho.map_or(entero.clone(), |a| {
        entero.replacen(
            "lavfi=[",
            &format!("lavfi=[scale_vt=w=min(iw\\,{a}):h=-2,{EN_LA_TARJETA},"),
            1,
        )
    })
}

/// Solo cambia de colores: ni recoge la luz ni la estira, que eso lo hace quien pinta, como con cualquier HDR10.
fn filtro(ancho: Option<u32>) -> String {
    let mide = ancho.map_or_else(
        || "upscaler=none:downscaler=none".to_owned(),
        |a| format!("w=min(iw\\,{a}):h=-2:downscaler=bilinear"),
    );
    format!(
        "{ETIQUETA}:lavfi=[{ADELANTE},libplacebo={mide}:colorspace=bt2020nc:color_primaries=bt2020:color_trc=smpte2084:\
         range=tv:format=p010le:peak_detect=false:tonemapping=clip:gamut_mode=clip,{COMO_ESTABA}]"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_el_perfil_5_de_lo_que_se_va_a_ver() {
        let video = |perfil: &str, mas: &str| format!(r#"{{"type":"video"{perfil}{mas}}}"#);
        let cinco = r#","dolby-vision-profile":5"#;
        let ocho = r#","dolby-vision-profile":8"#;
        for (pistas, vale) in [
            (vec![video(cinco, "")], true),
            (
                vec![r#"{"type":"audio"}"#.to_owned(), video(cinco, "")],
                true,
            ),
            (vec![video(ocho, "")], false),
            (vec![video("", "")], false),
            (vec![], false),
            // Una carátula no es el vídeo, y entre dos manda la elegida.
            (vec![video(cinco, r#","albumart":true"#)], false),
            (
                vec![video(cinco, ""), video("", r#","selected":true"#)],
                false,
            ),
            (
                vec![video("", ""), video(cinco, r#","selected":true"#)],
                true,
            ),
        ] {
            let lista = format!("[{}]", pistas.join(","));
            assert_eq!(del_cinco(&lista).is_some(), vale, "{lista}");
        }
        for roto in ["", "{}", "["] {
            assert!(del_cinco(roto).is_none());
        }
    }

    #[test]
    fn con_filtro_hasta_4k_a_30_y_por_encima_sin_el() {
        let de = |w: u32, h: u32, fps: f64| {
            llega(&serde_json::json!({"demux-w": w, "demux-h": h, "demux-fps": fps}))
        };
        assert!(de(3840, 2160, 23.976) && de(3840, 2160, 30.0) && de(4096, 2160, 24.0));
        assert!(!de(3840, 2160, 48.0) && !de(3840, 2160, 50.0) && !de(3840, 2160, 59.94));
        assert!(de(1920, 1080, 60.0));
        assert!(llega(&Value::Null), "sin saberlo, se prueba");
        assert!(filtro(None).contains("upscaler=none") && !filtro(None).contains("w="));
        assert!(filtro(Some(2_560)).contains("w=min(iw\\,2560):h=-2:"));
    }

    #[test]
    fn dentro_del_filtro_el_tiempo_no_vuelve_atras() {
        for ancho in [None, Some(2_560), Some(PEQUENO)] {
            let f = filtro(ancho);
            let dentro = f
                .split_once("lavfi=[")
                .and_then(|(_, d)| d.strip_suffix(']'));
            let dentro = dentro.expect("la cadena entera");
            assert!(
                dentro.starts_with(&format!("{ADELANTE},libplacebo=")),
                "{f}"
            );
            assert!(dentro.ends_with(&format!(",{COMO_ESTABA}")), "{f}");
        }
    }

    #[test]
    fn apagado_no_se_le_pone_a_ninguno() {
        let de = |w: u32, h: u32, fps: f64| serde_json::json!({"demux-w": w, "demux-h": h, "demux-fps": fps});
        for pista in [
            de(3840, 2160, 23.976),
            de(3840, 2160, 59.94),
            de(1920, 1080, 24.0),
            Value::Null,
        ] {
            assert!(!le_toca(&pista, false), "{pista}");
            assert_eq!(le_toca(&pista, true), llega(&pista), "{pista}");
        }
    }

    #[test]
    fn con_poca_memoria_se_abre_ya_estrecho() {
        let ancho = |gib: u64| ANCHOS[por_donde_empieza(Some(gib << 30))];
        assert_eq!((ancho(8), ancho(16), ancho(24)), (Some(1_920), None, None));
        assert_eq!(ANCHOS[por_donde_empieza(None)], None);
    }

    #[test]
    fn se_estrecha_antes_de_bajarla_y_los_colores_se_tocan_igual() {
        let f = filtro_estrechando_antes(Some(1_920));
        let antes = format!("scale_vt=w=min(iw\\,1920):h=-2,{EN_LA_TARJETA},");
        assert_eq!(f.replace(&antes, ""), filtro(None), "{f}");
        assert!(
            f.starts_with(&format!("{ETIQUETA}:lavfi=[scale_vt=")),
            "{f}"
        );
        assert_eq!(filtro_estrechando_antes(None), filtro(None));
    }

    #[test]
    fn si_pierde_se_estrecha_y_al_final_se_quita() {
        let pasos = std::iter::successors(Some(0), |c| mas_estrecho(*c));
        assert_eq!(
            pasos.map(|c| ANCHOS[c]).collect::<Vec<_>>(),
            ANCHOS,
            "pasa por todos, y detrás del último ya no hay otro"
        );
    }

    #[test]
    fn solo_baja_si_pierde_de_seguido() {
        let empieza = Instant::now();
        let baja = |perdidas: &[u64]| {
            let mut r = Ritmo::default();
            let mut ratos = perdidas.iter().zip(0_u32..);
            ratos.any(|(p, i)| r.no_llega(empieza + Ritmo::RATO * i, *p))
        };
        assert!(
            !baja(&[0, 0, 0, 0]) && !baja(&[5, 5, 5]),
            "las de antes no cuentan"
        );
        assert!(!baja(&[0, 9, 9, 18, 18]), "un tropiezo suelto");
        assert!(!baja(&[0, 2, 4, 6, 8]), "alguna la pierde cualquiera");
        assert!(baja(&[0, 3, 6]));
        // Se pregunta muchas veces por segundo, y la cuenta es una.
        let mut r = Ritmo::default();
        assert!(!(0..1_900).any(|ms| r.no_llega(empieza + Duration::from_millis(ms), ms)));
    }
}
