//! La vista previa de la barra de tiempo: qué hay en el segundo que señala el puntero.
//!
//! La saca otro proceso como el del reproductor, encerrado igual, sin sonido y con lo mínimo, para que el
//! que se está viendo no se entere. Arranca la primera vez que se señala la barra y se suelta al rato de no
//! usarla. Solo hay un salto en vuelo: mientras tanto cuenta el último sitio señalado.

use rune::{Live, LiveText, NativeSurface, Tx};
use std::time::Duration;
use undaload_engines::emision::Emision;
use undaload_reproductor::{Orden, Reproductor, Suceso};

use super::{Fase, Viendo, despertador_de_la_imagen, lanzador_de_muestra};
use crate::formato;
use crate::runtime::Evento;
use crate::state::State;

/// Alto de la imagen, en puntos; el ancho sale de su proporción.
pub const ALTO: f32 = 104.0;
const ANCHO_MAXIMO: f32 = 230.0;
/// Se suelta al llevar esto sin usarse.
const SIN_USAR: f64 = 8.0;
/// Un salto que tarda más no va a llegar: quizá el archivo no deja ir y venir.
const ATASCO: f64 = 4.0;
/// Si en este tiempo no hay imagen y se ha topado con un trozo sin bajar, no la va a haber.
const PACIENCIA: f64 = 0.6;
/// Mientras se espera, cada cuánto se mira.
const ENTRE_MIRADAS: f64 = 0.2;
/// Fallos seguidos con los que se deja de intentar en este vídeo.
const INTENTOS: u8 = 2;

/// Lo que se está enseñando sobre la barra.
#[derive(Debug)]
pub struct Previa {
    reproductor: Option<Reproductor>,
    /// De dónde lee: su propia dirección, que no pide lo que aún no ha bajado.
    emision: Option<Emision>,
    numero: u64,
    /// Desde cuándo se está abriendo el archivo.
    abriendo: Option<f64>,
    /// El archivo está abierto y se puede ir a cualquier sitio.
    abierto: bool,
    /// Segundo que señala el puntero, si está sobre la barra.
    pub senalado: Option<f64>,
    /// Hay datos de ese segundo.
    hay: bool,
    /// El salto en vuelo: adónde, si es afinado y desde cuándo.
    pedido: Option<(f64, bool, Option<f64>)>,
    /// De qué segundo es la imagen que hay, y si ya está afinada.
    ensenado: Option<(f64, bool)>,
    sin_usar_desde: Option<f64>,
    fallos: u8,
    /// Dónde va el centro de la pieza, desde el principio de la barra.
    pub donde: Live<[f32; 2]>,
    /// El tiempo escrito.
    pub reloj: LiveText,
    /// Un fotograma fijo, para las escenas.
    pub(crate) muestra: Option<NativeSurface>,
}

impl Default for Previa {
    fn default() -> Self {
        Self {
            reproductor: None,
            emision: None,
            numero: 0,
            abriendo: None,
            abierto: false,
            senalado: None,
            hay: false,
            pedido: None,
            ensenado: None,
            sin_usar_desde: None,
            fallos: 0,
            donde: Live::new([0.0; 2]),
            reloj: LiveText::new("0:00"),
            muestra: None,
        }
    }
}

impl Previa {
    /// La imagen, si es de lo que se señala.
    pub fn imagen(&self) -> Option<&NativeSurface> {
        self.senalado?;
        if let Some(muestra) = &self.muestra {
            return Some(muestra);
        }
        (self.hay && self.ensenado.is_some())
            .then(|| self.reproductor.as_ref().map(Reproductor::superficie))?
    }

    /// Lo siguiente que hay que pedir: el fotograma clave más cercano, que es inmediato, y con el puntero
    /// quieto, el exacto.
    fn toca(&self) -> Option<(f64, bool)> {
        let senalado = self
            .senalado
            .filter(|_| self.hay && self.abierto && self.pedido.is_none())?;
        match self.ensenado {
            Some((segundo, afinado)) if segundo == senalado => {
                (!afinado).then_some((segundo, true))
            }
            _ => Some((senalado, false)),
        }
    }

    fn pedir(&mut self) {
        let Some((segundo, exacto)) = self.toca() else {
            return;
        };
        let Some(r) = &self.reproductor else { return };
        // Lo que faltara hasta ahora era de otro sitio.
        let _ = self.emision.as_ref().map(Emision::ha_faltado);
        self.pedido = Some((segundo, exacto, None));
        r.ordenar(Orden::Ir { segundo, exacto });
    }

    /// Suelta el proceso. Lo señalado se conserva: se sigue diciendo el tiempo.
    fn soltar(&mut self) {
        self.reproductor = None;
        self.emision = None;
        self.abriendo = None;
        self.abierto = false;
        self.pedido = None;
        self.ensenado = None;
        self.sin_usar_desde = None;
    }

    /// Lo que se espera lleva `lleva` segundos: ¿se deja de esperar? Que falte un trozo no es un fallo, y en
    /// otro sitio se vuelve a intentar.
    fn rendirse(&mut self, lleva: f64, falta: bool) -> bool {
        if falta && lleva >= PACIENCIA {
            self.hay = false;
        } else if lleva >= ATASCO {
            self.fallos += 1;
        } else {
            return false;
        }
        self.soltar();
        true
    }

    /// Un suceso de su proceso. Devuelve si hay que volver a pintar.
    fn recibir(&mut self, suceso: &Suceso) -> bool {
        match suceso {
            Suceso::Abierto(_) => {
                self.abierto = true;
                self.pedir();
                false
            }
            // Antes de pedir nada llega el del principio, que no es de donde se señala.
            Suceso::Cuadro(_) => {
                let Some((segundo, exacto, _)) = self.pedido.take() else {
                    return false;
                };
                self.fallos = 0;
                let antes = self.ensenado.replace((segundo, exacto));
                self.pedir();
                antes.is_none()
            }
            Suceso::Fallo(_) | Suceso::Muerto => {
                self.fallos += 1;
                self.soltar();
                true
            }
            _ => false,
        }
    }
}

/// Lo que mide la imagen de un vídeo de esa proporción.
pub fn medida(proporcion: f64) -> [f32; 2] {
    let ancho = (f64::from(ALTO) * proporcion) as f32;
    if ancho > ANCHO_MAXIMO {
        [ANCHO_MAXIMO, ANCHO_MAXIMO / proporcion as f32]
    } else {
        [ancho.max(58.0), ALTO]
    }
}

/// El puntero señala un segundo de la barra, a `x` puntos de su principio; o deja de señalarla.
pub fn senalar(s: &mut State, segundo: Option<f64>, x: f32, tx: &mut Tx) {
    let motores = s.entorno.motores();
    let Some(v) = &mut s.viendo else { return };
    let segundo = segundo.filter(|_| v.fase == Fase::Abierto && v.arrastre.is_none());
    let estaba = v.previa.senalado.is_some();
    // A segundos justos: moverse un punto no merece otro salto.
    let segundo = segundo.map(|g| g.max(0.0).floor());
    let p = &mut v.previa;
    if let Some(g) = segundo {
        p.donde.set([x, 0.0]);
        p.reloj.set(formato::reloj(g as u64));
    }
    if p.senalado != segundo {
        p.senalado = segundo;
        let hay = match (segundo, v.duracion.filter(|d| *d > 0.0)) {
            (Some(g), Some(dura)) => {
                v.con_imagen()
                    && !v.en_la_tele()
                    && v.en_linea.as_ref().is_none_or(|e| e.hay(g))
                    && motores.hay_en(&v.id, v.indice, g / dura)
            }
            _ => false,
        };
        let habia = std::mem::replace(&mut v.previa.hay, hay);
        if hay {
            arrancar(s);
        }
        if let Some(v) = &mut s.viendo {
            v.previa.pedir();
            if habia != hay {
                tx.request_poll();
                return;
            }
        }
    }
    if estaba == segundo.is_some() {
        // Solo se ha movido: ni se vuelve a montar la pantalla.
        tx.live_only();
    } else {
        tx.request_poll();
    }
}

fn arrancar(s: &mut State) {
    let puede = s
        .viendo
        .as_ref()
        // De un disco no hay un archivo suelto del que sacarlas.
        .is_some_and(|v| {
            v.previa.reproductor.is_none() && v.previa.fallos < INTENTOS && v.disco().is_none()
        });
    if !puede {
        return;
    }
    let (Some(lanzador), numero) = (lanzador_de_muestra(s), s.entorno.numero()) else {
        return;
    };
    let (buzon, despertador) = (s.entorno.buzon(), despertador_de_la_imagen(s));
    let Some(v) = &mut s.viendo else { return };
    let Some(m) = &v.material else { return };
    let Ok(emision) = m.emision.muestra() else {
        return;
    };
    let contar = move |suceso| buzon.enviar(Evento::Previa(numero, suceso));
    match Reproductor::arrancar(&lanzador, emision.puerto(), contar, despertador) {
        Ok(r) => {
            v.previa.numero = numero;
            v.previa.reproductor = Some(r);
            v.previa.emision = Some(emision);
        }
        Err(_) => v.previa.fallos = INTENTOS,
    }
}

/// Lo que cuenta el proceso de la vista previa. Nunca toca lo que se está viendo.
pub fn recibir(s: &mut State, numero: u64, suceso: &Suceso) -> bool {
    let Some(v) = s
        .viendo
        .as_mut()
        .filter(|v| v.previa.numero == numero && v.previa.reproductor.is_some())
    else {
        return false;
    };
    if matches!(suceso, Suceso::Listo) {
        let [ancho, alto] = medida(v.proporcion_util().into());
        if let (Some(r), Some(emision)) = (&v.previa.reproductor, &v.previa.emision) {
            // Al doble, para una pantalla Retina.
            r.ordenar(Orden::Tamano {
                ancho: (ancho * 2.0) as u32,
                alto: (alto * 2.0) as u32,
            });
            r.ordenar(Orden::AntesDeAbrir {
                sonido: None,
                a_medias: v.empieza_a_medias(),
                // Los fotogramas sueltos ya leen aún menos.
                leer_poco: false,
            });
            r.ordenar(Orden::Abrir {
                url: emision.url().to_owned(),
                desde: v.previa.senalado.unwrap_or_default(),
                volumen: 0.0,
                pausa: true,
                lista: v
                    .material
                    .as_ref()
                    .and_then(|m| m.enlinea.as_ref())
                    .is_some_and(|e| e.es_lista()),
                de_audio: false,
            });
        }
        return false;
    }
    v.previa.recibir(suceso)
}

/// Suelta lo que ya no se usa y lo que se ha atascado. Devuelve si hay que volver a pintar.
pub(super) fn latir(v: &mut Viendo, ahora: f64, tx: &mut Tx) -> bool {
    if v.fase != Fase::Abierto || v.arrastre.is_some() {
        v.previa.hay = false;
        return v.previa.senalado.take().is_some();
    }
    let p = &mut v.previa;
    if p.reproductor.is_none() {
        return false;
    }
    let esperando = match &mut p.pedido {
        Some((_, _, desde)) => Some(desde),
        None if !p.abierto => Some(&mut p.abriendo),
        None => None,
    };
    if let Some(desde) = esperando {
        let lleva = ahora - *desde.get_or_insert(ahora);
        // Preguntarlo lo borra: antes de tiempo se perdería.
        let falta = lleva >= PACIENCIA && p.emision.as_ref().is_some_and(Emision::ha_faltado);
        if p.rendirse(lleva, falta) {
            return true;
        }
        crate::reloj::Reloj::Previa.en(tx, Duration::from_secs_f64(ENTRE_MIRADAS));
    }
    if p.senalado.is_some() {
        p.sin_usar_desde = None;
        return false;
    }
    let espera = SIN_USAR - (ahora - *p.sin_usar_desde.get_or_insert(ahora));
    if espera <= 0.0 {
        p.soltar();
    } else {
        tx.wake_after(Duration::from_secs_f64(espera + 0.05));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abierta() -> Previa {
        Previa {
            abierto: true,
            hay: true,
            senalado: Some(100.0),
            ..Previa::default()
        }
    }

    #[test]
    fn primero_el_mas_cercano_y_con_el_puntero_quieto_el_exacto() {
        let mut p = abierta();
        assert_eq!(p.toca(), Some((100.0, false)));
        p.ensenado = Some((100.0, false));
        assert_eq!(p.toca(), Some((100.0, true)));
        p.ensenado = Some((100.0, true));
        assert_eq!(p.toca(), None);
        p.senalado = Some(140.0);
        assert_eq!(p.toca(), Some((140.0, false)));
    }

    #[test]
    fn con_un_salto_en_vuelo_no_se_pide_otro_y_despues_cuenta_el_ultimo() {
        let mut p = abierta();
        p.pedido = Some((100.0, false, None));
        for segundo in [110.0, 120.0, 130.0] {
            p.senalado = Some(segundo);
            assert_eq!(p.toca(), None);
        }
        p.recibir(&Suceso::Cuadro(1));
        assert_eq!(p.ensenado, Some((100.0, false)));
        assert_eq!(p.toca(), Some((130.0, false)), "el último señalado");
    }

    #[test]
    fn el_fotograma_del_principio_no_es_de_donde_se_senala() {
        let mut p = abierta();
        assert!(!p.recibir(&Suceso::Cuadro(1)));
        assert_eq!(p.ensenado, None);
    }

    #[test]
    fn si_ese_trozo_no_ha_bajado_queda_el_tiempo_y_en_otro_se_intenta() {
        let mut p = abierta();
        p.pedido = Some((100.0, false, Some(0.0)));
        assert!(!p.rendirse(0.3, true), "aún puede bastar con lo que hay");
        assert!(!p.rendirse(1.0, false), "solo tarda");
        assert!(p.rendirse(1.0, true));
        assert_eq!((p.fallos, p.hay, p.senalado), (0, false, Some(100.0)));
        assert!(p.rendirse(5.0, false));
        assert_eq!(p.fallos, 1, "un atasco sí es un fallo");
    }

    #[test]
    fn si_falla_queda_el_tiempo_y_no_se_insiste() {
        let mut p = abierta();
        p.recibir(&Suceso::Fallo("loading failed".to_owned()));
        p.recibir(&Suceso::Muerto);
        assert!(p.fallos >= INTENTOS && p.imagen().is_none());
        assert_eq!(p.senalado, Some(100.0));
    }

    #[test]
    fn la_imagen_tiene_la_forma_del_video() {
        assert_eq!(medida(1.0), [ALTO, ALTO]);
        let [ancho, alto] = medida(2.39);
        assert!(ancho <= ANCHO_MAXIMO && (ancho / alto - 2.39).abs() < 0.01);
    }
}
