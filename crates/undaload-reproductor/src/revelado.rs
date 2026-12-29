//! Cómo se ve la imagen: su forma, su luz, su color y, en lo antiguo, las rayas y la nitidez. Todo son
//! números acotados; de fuera no llega nunca el texto de un filtro.

use std::io::Write as _;
use std::os::fd::{AsRawFd as _, OwnedFd};

use crate::mensajes::{Mejora, Rayas, Revelado};
use crate::mpv::Mpv;

/// Con qué se reconoce la vuelta de lado a lado entre los filtros.
const ESPEJO: &str = "@espejo";
/// Realza los bordes de lo que se agranda.
const NITIDEZ: &str = include_str!("../sombras/nitidez.glsl");
/// Rehace las líneas de un dibujo y dobla su tamaño: Anime4K, de bloc97, con licencia MIT.
const DIBUJOS: &str = include_str!("../sombras/dibujos.glsl");
/// Lo que se acerca o se aleja, como mucho: el doble o la mitad.
const ZUM: f32 = 1.0;

/// La imagen de un reproductor.
pub(crate) struct Laboratorio {
    mpv: &'static Mpv,
    puesto: Revelado,
    /// Por dónde lee mpv cada sombreador, según se van usando.
    sombras: Vec<(Mejora, OwnedFd)>,
}

/// Deja un texto donde mpv lo pueda abrir como un archivo. Los sombreadores solo los lee de uno, y desde la caja
/// no se puede escribir ninguno. Se lee una vez: mpv lo recuerda por su ruta, que ya no cambia.
fn como_archivo(texto: &'static str) -> Result<OwnedFd, String> {
    let (lee, mut escribe) = std::io::pipe().map_err(|e| e.to_string())?;
    // En una tubería no cabe entero: se va dando según se lee.
    std::thread::spawn(move || escribe.write_all(texto.as_bytes()));
    Ok(lee.into())
}

/// Una luz o un color, de -100 a 100.
fn punto(v: i8) -> String {
    v.clamp(-100, 100).to_string()
}

/// El filtro del espejo trabaja en memoria normal, y lo que abre el chip se queda en la de la tarjeta gráfica: mientras
/// esté puesto, se pide que lo devuelva.
fn quien_la_abre(r: &Revelado) -> &'static str {
    match (r.sin_chip, r.espejo) {
        (true, _) => "no",
        (false, true) => "auto-copy-safe",
        (false, false) => "auto-safe",
    }
}

/// Una forma razonable: ni una raya ni una columna.
fn forma(f: Option<f32>) -> Option<f32> {
    f.filter(|f| f.is_finite() && (0.2..=5.0).contains(f))
}

/// Lo que queda de una imagen de `ancho` por `alto` al darle esa forma quitando lo que sobra, centrado.
fn recorte(ancho: u32, alto: u32, forma: f32) -> Option<String> {
    let (w, h) = (f64::from(ancho), f64::from(alto));
    let forma = f64::from(forma);
    if ancho < 16 || alto < 16 {
        return None;
    }
    let (cw, ch) = if w / h > forma {
        (h * forma, h)
    } else {
        (w, w / forma)
    };
    // Pares: con los colores a la mitad, un punto suelto deja un borde de otro color.
    let par = |v: f64| ((v / 2.0).round() * 2.0).max(16.0) as u32;
    let (cw, ch) = (par(cw).min(ancho), par(ch).min(alto));
    let (x, y) = ((ancho - cw) / 4 * 2, (alto - ch) / 4 * 2);
    Some(format!("{cw}x{ch}+{x}+{y}"))
}

impl Laboratorio {
    pub fn nuevo(mpv: &'static Mpv) -> Self {
        Self {
            mpv,
            puesto: Revelado::default(),
            sombras: Vec::new(),
        }
    }

    /// Lo cambia. Solo se toca lo que es distinto: un filtro de más se notaría en la imagen. El recorte se mide
    /// con la imagen ya abierta.
    pub fn revelar(&mut self, r: Revelado) -> Result<(), String> {
        let antes = std::mem::replace(&mut self.puesto, r.clone());
        let poner = |que: &str, valor: &str| self.mpv.ordenar(&["set", que, valor]);
        for (que, valor, era) in [
            ("brightness", r.brillo, antes.brillo),
            ("contrast", r.contraste, antes.contraste),
            ("saturation", r.saturacion, antes.saturacion),
            ("gamma", r.gamma, antes.gamma),
            ("hue", r.tono, antes.tono),
        ] {
            if valor != era {
                poner(que, &punto(valor))?;
            }
        }
        if r.forma != antes.forma {
            let valor = forma(r.forma).map_or_else(|| "no".to_owned(), |f| format!("{f:.4}"));
            poner("video-aspect-override", &valor)?;
        }
        if r.recorte != antes.recorte {
            self.recortar(r.recorte)?;
        }
        if r.giro != antes.giro {
            poner("video-rotate", &(u32::from(r.giro % 4) * 90).to_string())?;
        }
        if r.llenar != antes.llenar {
            poner("panscan", if r.llenar { "1.0" } else { "0.0" })?;
        }
        if (r.zum - antes.zum).abs() > f32::EPSILON {
            let zum = if r.zum.is_finite() {
                r.zum.clamp(-ZUM, ZUM)
            } else {
                0.0
            };
            poner("video-zoom", &format!("{zum:.3}"))?;
        }
        if r.rayas != antes.rayas {
            poner(
                "deinterlace",
                match r.rayas {
                    Rayas::Solas => "auto",
                    Rayas::Quitar => "yes",
                    Rayas::Dejar => "no",
                },
            )?;
        }
        if r.mejora != antes.mejora {
            self.mejorar(r.mejora)?;
        }
        if quien_la_abre(&r) != quien_la_abre(&antes) {
            poner("hwdec", quien_la_abre(&r))?;
        }
        if r.espejo != antes.espejo {
            if r.espejo {
                self.mpv
                    .ordenar(&["vf", "add", &format!("{ESPEJO}:hflip")])?;
            } else {
                self.mpv.ordenar(&["vf", "remove", ESPEJO])?;
            }
        }
        Ok(())
    }

    /// Los sombreadores son los de aquí: de fuera no se acepta ninguno.
    fn mejorar(&mut self, como: Mejora) -> Result<(), String> {
        let poner = |que: &str, valor: &str| self.mpv.ordenar(&["set", que, valor]);
        self.mpv
            .ordenar(&["change-list", "glsl-shaders", "clr", ""])?;
        let mejor = como != Mejora::Ninguna;
        // Los que trae mpv, uno rápido y otro mejor, y sin los escalones de los cielos comprimidos.
        poner("scale", if mejor { "ewa_lanczossharp" } else { "lanczos" })?;
        poner("cscale", if mejor { "ewa_lanczossoft" } else { "" })?;
        poner("deband", if mejor { "yes" } else { "no" })?;
        let texto = match como {
            Mejora::Ninguna => return Ok(()),
            Mejora::Pelicula => NITIDEZ,
            Mejora::Dibujos => DIBUJOS,
        };
        if !self.sombras.iter().any(|(de, _)| *de == como) {
            self.sombras.push((como, como_archivo(texto)?));
        }
        let suya = self.sombras.iter().find(|(de, _)| *de == como);
        let ruta = suya.map_or_else(String::new, |(_, f)| format!("/dev/fd/{}", f.as_raw_fd()));
        self.mpv
            .ordenar(&["change-list", "glsl-shaders", "append", &ruta])
    }

    fn recortar(&self, a: Option<f32>) -> Result<(), String> {
        let lado = |que: &str| self.mpv.leer(que)?.parse::<f64>().ok().filter(|n| *n > 0.0);
        // Los puntos de algunos vídeos no son cuadrados: la forma se mide como se ve.
        let medida = lado("video-params/w").zip(lado("video-params/h"));
        let par = lado("video-params/par").unwrap_or(1.0);
        let valor = forma(a)
            .zip(medida)
            .and_then(|(forma, (w, h))| recorte(w as u32, h as u32, forma / par as f32));
        self.mpv
            .ordenar(&["set", "video-crop", valor.as_deref().unwrap_or("")])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_recorta_centrado_y_nunca_fuera() {
        assert_eq!(recorte(1920, 1080, 2.4).as_deref(), Some("1920x800+0+140"));
        assert_eq!(
            recorte(1920, 1080, 4.0 / 3.0).as_deref(),
            Some("1440x1080+240+0")
        );
        assert_eq!(
            recorte(720, 576, 16.0 / 9.0).as_deref(),
            Some("720x404+0+86")
        );
        assert_eq!(recorte(8, 8, 1.0), None);
        assert_eq!(forma(Some(f32::NAN)), None);
        assert_eq!(forma(Some(90.0)), None);
    }
}
