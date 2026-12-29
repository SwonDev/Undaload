//! Cómo se ve cada obra: subtítulos, sonido, velocidad y volumen. Se elige una vez y vale para el
//! episodio siguiente, aunque llegue en otra descarga.
//!
//! De una pista no se guarda su número, que cambia de un archivo a otro, sino sus señas: idioma,
//! título, si son forzados y de dónde salen.

use serde::{Deserialize, Serialize};
use undaload_engines::fallos::HaFallado as _;
use undaload_reproductor::{Orden, Pista, Revelado, Tipo, VOLUMEN_MAXIMO};

use super::idiomas::son_forzados;
use super::{Viendo, idioma};
use crate::state::State;

/// Velocidades que se ofrecen.
pub const VELOCIDADES: [f64; 8] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0];

/// Lo que distingue a una pista de las demás de su archivo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Senas {
    idioma: Option<String>,
    titulo: Option<String>,
    forzados: bool,
    /// Vienen en su propio archivo.
    sueltos: bool,
    /// Qué puesto ocupaba entre las de su clase.
    puesto: usize,
}

impl Senas {
    /// Las de lo que viene en su propio archivo.
    pub(super) fn de_otro_archivo(idioma: Option<&str>, titulo: &str) -> Self {
        Self {
            idioma: idioma.map(str::to_owned),
            titulo: Some(titulo.to_owned()).filter(|t| !t.is_empty()),
            sueltos: true,
            ..Self::default()
        }
    }

    /// Venía en su propio archivo.
    pub(super) fn sueltos(&self) -> bool {
        self.sueltos
    }
}

/// Lo elegido en los subtítulos. No haber elegido es otra cosa.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Subtitulado {
    /// Se quitaron.
    Ninguno,
    /// Se pusieron estos.
    Con(Senas),
}

/// Lo que se recuerda de una obra. Lo que falta es que no se ha tocado, y vale lo de siempre.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Como {
    pub(super) subtitulos: Option<Subtitulado>,
    /// Los que van arriba, a la vez.
    pub(super) segundos: Option<Subtitulado>,
    pub(super) sonido: Option<Senas>,
    /// Lo de otros archivos que se le ha puesto a cada uno de sus vídeos.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) de_otro: Vec<super::ajenos::DeOtro>,
    /// Las cabeceras se saltan solas.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) cabeceras_solas: bool,
    /// Cómo se ve la imagen, si no es como viene.
    pub(super) imagen: Option<Revelado>,
    pub(super) retraso: Option<f64>,
    pub(super) tamano: Option<f32>,
    pub(super) velocidad: Option<f64>,
    pub(super) volumen: Option<f32>,
    /// Lo que haya guardado otra versión: se conserva como estaba.
    #[serde(flatten)]
    otras: serde_json::Map<String, serde_json::Value>,
}

impl Como {
    /// Lo guardado; lo que no se entienda o se salga de lo posible, como si no se hubiera tocado.
    fn leer(texto: &str) -> Self {
        let mut como: Self = serde_json::from_str(texto).unwrap_or_default();
        como.retraso = como.retraso.filter(|r| r.is_finite() && r.abs() <= 600.0);
        como.tamano = como.tamano.filter(|t| super::TAMANOS.contains(t));
        como.volumen = como
            .volumen
            .filter(|v| (0.0..=VOLUMEN_MAXIMO as f32).contains(v));
        como.velocidad = como.velocidad.filter(|v| (0.25..=4.0).contains(v));
        como
    }
}

/// Lee lo que se recuerda de cada obra al abrir la app.
pub(crate) fn empezar(s: &mut State) {
    if !s.entorno.mudo {
        // Preguntárselos a macOS tarda, y hacen falta al abrir un vídeo.
        s.entorno.lanzar(async {
            let _ = tokio::task::spawn_blocking(undaload_sistema::idiomas::preferidos).await;
        });
    }
    let motores = s.entorno.motores();
    s.como_se_ve = motores
        .store()
        .como_se_ven()
        .unwrap_or_default()
        .into_iter()
        .map(|(obra, texto)| (obra, Como::leer(&texto)))
        .collect();
}

/// Lo que se recuerda de lo que se está viendo.
pub(super) fn de_la_obra(s: &State) -> Como {
    s.viendo
        .as_ref()
        .and_then(|v| s.como_se_ve.get(&v.obra))
        .cloned()
        .unwrap_or_default()
}

/// Cambia lo que se recuerda de lo que se está viendo.
pub(super) fn recordar(s: &mut State, cambio: impl FnOnce(&mut Como)) {
    let Some(v) = &s.viendo else { return };
    let obra = v.obra.clone();
    let como = s.como_se_ve.entry(obra).or_default();
    let antes = como.clone();
    cambio(como);
    if *como == antes {
        return;
    }
    guardar(s);
}

/// Escribe lo que se recuerda de lo que se está viendo.
pub(super) fn guardar(s: &State) {
    let Some(obra) = s
        .viendo
        .as_ref()
        .filter(|v| !v.sin_rastro(s))
        .map(|v| v.obra.clone())
    else {
        return;
    };
    guardar_la_de(s, &obra);
}

/// Escribe lo que se recuerda de una obra.
pub(super) fn guardar_la_de(s: &State, obra: &str) {
    let Some(Ok(texto)) = s.como_se_ve.get(obra).map(serde_json::to_string) else {
        return;
    };
    let obra = obra.to_owned();
    let motores = s.entorno.motores();
    // Si no se puede escribir, vale lo que recuerda la app mientras esté abierta.
    s.entorno.lanzar(async move {
        let _ = tokio::task::spawn_blocking(move || {
            motores
                .store()
                .guardar_como_se_ve(&obra, &texto)
                .ha_fallado("reproductor")
        })
        .await;
    });
}

/// El volumen de lo que se ve, de 0 a [`VOLUMEN_MAXIMO`].
pub fn volumen(s: &State) -> f32 {
    // La música suena siempre igual de fuerte, sea de quien sea, salvo la que se haya reforzado.
    if s.viendo.as_ref().is_some_and(|v| v.es_musica()) {
        let reforzado = de_la_obra(s).volumen.filter(|v| *v > 100.0);
        return reforzado.unwrap_or(s.preferencias.volumen);
    }
    de_la_obra(s).volumen.unwrap_or(s.preferencias.volumen)
}

/// El tamaño de sus subtítulos, en tanto por ciento.
pub fn tamano(s: &State) -> f32 {
    de_la_obra(s)
        .tamano
        .unwrap_or_else(|| super::aspecto::tamano_de_serie(s))
}

/// A qué velocidad se ve.
pub fn velocidad(s: &State) -> f64 {
    if let Some(v) = s.viendo.as_ref().filter(|v| v.es_musica()) {
        return v.velocidad;
    }
    de_la_obra(s).velocidad.unwrap_or(1.0)
}

/// «1,25×».
pub fn velocidad_escrita(velocidad: f64) -> String {
    let cifras = format!("{velocidad:.2}");
    let cifras = cifras.trim_end_matches('0').trim_end_matches('.');
    format!("{}×", undaload_idioma::con_su_coma(cifras))
}

/// Cambia la velocidad. En la tele no se ofrece: allí manda ella.
pub fn poner_velocidad(s: &mut State, velocidad: f64) {
    let Some(v) = s.viendo.as_mut().filter(|v| !v.en_la_tele()) else {
        return;
    };
    v.lista = None;
    v.velocidad = velocidad;
    v.ordenar(Orden::Velocidad(velocidad));
    v.decir(tf!("Velocidad: {}", velocidad_escrita(velocidad)));
    if v.es_musica() {
        crate::musica::recordar_velocidad(s, velocidad);
    } else {
        recordar(s, |c| c.velocidad = Some(velocidad));
    }
}

/// Pasa a la velocidad siguiente o a la anterior.
pub(super) fn mover_velocidad(s: &mut State, pasos: isize) {
    let actual = velocidad(s);
    let puesto = VELOCIDADES
        .iter()
        .position(|v| *v >= actual - 0.01)
        .unwrap_or(VELOCIDADES.len() - 1);
    let destino = puesto
        .saturating_add_signed(pasos)
        .min(VELOCIDADES.len() - 1);
    poner_velocidad(s, VELOCIDADES[destino]);
}

/// En qué idioma suele poner los subtítulos: el que más obras tienen puesto, y si empatan, el que vaya antes en
/// `mios`. Sin haberlos elegido en ninguna no se sabe.
pub(super) fn idioma_habitual(s: &State, mios: &[&'static str]) -> Option<&'static str> {
    let mut veces: std::collections::BTreeMap<&'static str, usize> = Default::default();
    for como in s.como_se_ve.values() {
        if let Some(Subtitulado::Con(suyos)) = &como.subtitulos
            && let Some(codigo) = suyos.idioma.as_deref().and_then(super::idiomas::codigo)
        {
            *veces.entry(codigo).or_default() += 1;
        }
    }
    let puesto = |c: &str| mios.iter().position(|m| *m == c).unwrap_or(usize::MAX);
    veces
        .into_iter()
        .max_by_key(|(codigo, n)| (*n, std::cmp::Reverse(puesto(codigo))))
        .map(|(codigo, _)| codigo)
}

fn idioma_de(p: &Pista) -> Option<String> {
    let suyo = p.idioma.as_deref().filter(|i| *i != "und")?;
    Some(idioma(suyo).map_or_else(|| suyo.to_lowercase(), str::to_owned))
}

/// Las señas de una pista entre las de su clase.
pub(super) fn senas(pistas: &[Pista], tipo: Tipo, id: i64) -> Option<Senas> {
    let (puesto, p) = pistas
        .iter()
        .filter(|p| p.tipo == tipo)
        .enumerate()
        .find(|(_, p)| p.id == id)?;
    Some(Senas {
        idioma: idioma_de(p),
        titulo: p.titulo.clone().filter(|t| !t.is_empty()),
        forzados: son_forzados(p),
        sueltos: p.origen.is_some(),
        puesto,
    })
}

/// La pista que mejor responde a unas señas, y si es del mismo sitio. Nada si ninguna lo es: en otro
/// idioma no es la que se eligió.
pub(super) fn la_que_era(pistas: &[Pista], tipo: Tipo, s: &Senas) -> Option<(i64, bool)> {
    let suyas = || pistas.iter().filter(|p| p.tipo == tipo).enumerate();
    let (_, id, igual) = suyas()
        .filter_map(|(puesto, p)| {
            let titulo = p.titulo.as_ref().filter(|t| !t.is_empty());
            let mismo_titulo = s.titulo.is_some() && s.titulo.as_ref() == titulo;
            let igual = p.origen.is_some() == s.sueltos;
            match (&s.idioma, idioma_de(p)) {
                (Some(era), Some(es)) if *era != es => return None,
                (Some(_), Some(_)) => {}
                // Sin idioma en alguna de las dos, tiene que haber otra cosa que las una.
                _ if mismo_titulo => {}
                _ if s.idioma.is_none() && s.titulo.is_none() && puesto == s.puesto => {}
                _ => return None,
            }
            let puntos = [
                (son_forzados(p) == s.forzados, 8),
                (igual, 4),
                (mismo_titulo, 2),
                (puesto == s.puesto, 1),
            ];
            let puntos: u8 = puntos.iter().filter(|(si, _)| *si).map(|(_, n)| n).sum();
            // A igualdad, la primera.
            Some(((puntos, usize::MAX - puesto), p.id, igual))
        })
        .max_by_key(|(puntos, ..)| *puntos)?;
    Some((id, igual))
}

impl Viendo {
    /// Pone el sonido y los subtítulos que se eligieron en esta obra, según van apareciendo las pistas.
    /// Lo que la persona cambie ahora manda. Devuelve si lo de los subtítulos ya está decidido.
    pub(super) fn poner_lo_de_siempre(&mut self, como: &Como) {
        if !self.sonido_decidido
            && let Some(era) = &como.sonido
            && self.de(Tipo::Audio).next().is_some()
        {
            self.sonido_decidido = true;
            if let Some((id, _)) = la_que_era(&self.pistas, Tipo::Audio, era)
                && !self.de(Tipo::Audio).any(|p| p.id == id && p.puesta)
            {
                self.ordenar(Orden::Audio(id));
                self.rehacer_tele();
            }
        }
        self.poner_los_segundos(como);
        if self.subtitulos_decididos {
            return;
        }
        match &como.subtitulos {
            None => {}
            Some(Subtitulado::Ninguno) => {
                self.subtitulos_decididos = true;
                if self.con_subtitulos() {
                    self.ordenar(Orden::Subtitulos(None));
                    self.rehacer_tele();
                }
            }
            Some(Subtitulado::Con(era)) => {
                let Some((id, igual)) = la_que_era(&self.pistas, Tipo::Subtitulos, era) else {
                    return;
                };
                // Los sueltos llegan después de abrirse: hasta entonces valen otros del mismo idioma.
                self.subtitulos_decididos = igual;
                if !self.de(Tipo::Subtitulos).any(|p| p.id == id && p.puesta) {
                    self.ordenar(Orden::Subtitulos(Some(id)));
                    self.rehacer_tele();
                }
            }
        }
    }
}

impl Viendo {
    /// Pone los segundos subtítulos que se eligieron en esta obra, si están.
    fn poner_los_segundos(&mut self, como: &Como) {
        let Some(Subtitulado::Con(era)) = &como.segundos else {
            return;
        };
        if self.segundos_decididos {
            return;
        }
        let Some((id, igual)) = la_que_era(&self.pistas, Tipo::Subtitulos, era) else {
            return;
        };
        self.segundos_decididos = igual;
        let ya = self.pistas.iter().any(|p| p.id == id && p.segunda);
        if !ya {
            self.ordenar(Orden::SegundosSubtitulos(Some(id)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::escenas::pista;

    fn suelta(id: i64, titulo: &str, idioma: &str) -> Pista {
        Pista {
            origen: Some(format!("http://127.0.0.1/{id}")),
            ..pista(id, Tipo::Subtitulos, idioma, titulo, false)
        }
    }

    #[test]
    fn la_misma_pista_se_encuentra_aunque_cambie_de_numero() {
        let antes = [
            pista(1, Tipo::Audio, "eng", "", true),
            pista(2, Tipo::Audio, "spa", "", false),
            pista(1, Tipo::Subtitulos, "spa", "Forzados", false),
            pista(2, Tipo::Subtitulos, "spa", "", false),
            pista(3, Tipo::Subtitulos, "eng", "", false),
        ];
        let ahora = [
            pista(1, Tipo::Audio, "es", "", true),
            pista(2, Tipo::Audio, "en", "", false),
            pista(1, Tipo::Subtitulos, "en", "", false),
            pista(4, Tipo::Subtitulos, "es", "Forced", false),
            pista(7, Tipo::Subtitulos, "es", "Completos", false),
        ];
        let sigue = |tipo, id| {
            let era = senas(&antes, tipo, id).expect("estaba");
            la_que_era(&ahora, tipo, &era).map(|(id, _)| id)
        };
        assert_eq!(sigue(Tipo::Audio, 1), Some(2), "inglés");
        assert_eq!(sigue(Tipo::Audio, 2), Some(1), "español");
        assert_eq!(sigue(Tipo::Subtitulos, 1), Some(4), "los forzados");
        assert_eq!(sigue(Tipo::Subtitulos, 2), Some(7), "los completos");
        assert_eq!(sigue(Tipo::Subtitulos, 3), Some(1), "inglés");
    }

    #[test]
    fn en_otro_idioma_no_es_la_que_se_eligio() {
        let era = senas(&[suelta(1, "", "fr")], Tipo::Subtitulos, 1).expect("estaba");
        assert_eq!(
            la_que_era(
                &[pista(1, Tipo::Subtitulos, "en", "", false)],
                Tipo::Subtitulos,
                &era
            ),
            None
        );
        // Los del propio archivo sirven mientras llegan los sueltos.
        let dentro = pista(2, Tipo::Subtitulos, "fre", "", false);
        assert_eq!(
            la_que_era(std::slice::from_ref(&dentro), Tipo::Subtitulos, &era),
            Some((2, false))
        );
        assert_eq!(
            la_que_era(&[dentro, suelta(3, "", "fr")], Tipo::Subtitulos, &era),
            Some((3, true))
        );
    }

    #[test]
    fn sin_idioma_ni_titulo_vale_el_puesto_que_ocupaba() {
        let pistas = [
            pista(5, Tipo::Audio, "", "", true),
            pista(9, Tipo::Audio, "", "", false),
        ];
        let era = senas(&pistas, Tipo::Audio, 9).expect("estaba");
        assert_eq!(la_que_era(&pistas, Tipo::Audio, &era), Some((9, true)));
        assert_eq!(la_que_era(&pistas[..1], Tipo::Audio, &era), None);
    }

    #[test]
    fn lo_guardado_vuelve_igual_y_lo_imposible_no_vale() {
        let como = Como {
            subtitulos: Some(Subtitulado::Ninguno),
            retraso: Some(-0.4),
            velocidad: Some(1.5),
            volumen: Some(40.0),
            ..Como::default()
        };
        let texto = serde_json::to_string(&como).expect("escribir");
        assert_eq!(Como::leer(&texto), como);
        assert_eq!(Como::leer("no es esto"), Como::default());
        let raro = Como::leer(r#"{"velocidad": 900.0, "volumen": -3.0, "nuevo": 7}"#);
        assert_eq!((raro.velocidad, raro.volumen), (None, None));
        assert!(
            serde_json::to_string(&raro)
                .expect("escribir")
                .contains("nuevo"),
            "lo de otra versión se conserva"
        );
    }

    #[test]
    fn la_velocidad_se_escribe_como_se_dice() {
        let escritas: Vec<String> = [0.5, 1.0, 1.25, 2.0].map(velocidad_escrita).into();
        assert_eq!(escritas, ["0,5×", "1×", "1,25×", "2×"]);
    }
}
