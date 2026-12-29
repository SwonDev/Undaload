//! Lo que se elige para ver y lo que hay abierto encima de la imagen.

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use undaload_reproductor::{Aspecto, Voces};

use super::detras::Detras;
use super::salidas::Elegida;

/// Lo elegido para ver, que se recuerda.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gustos {
    /// Segundos que saltan las flechas y los botones.
    pub salto: u16,
    /// Por dónde suena; sin nada, por donde suene el Mac.
    pub salida: Option<Elegida>,
    /// Cómo se ven los subtítulos.
    pub aspecto: Aspecto,
    /// Lo ha elegido aquí. Si no, vale el que tenga puesto en Accesibilidad de macOS.
    pub aspecto_propio: bool,
    /// Lo que se le hace al sonido para oír mejor lo que se dice.
    pub voces: Voces,
    /// El sonido sale como está en el archivo, para el receptor.
    pub sin_tocar: bool,
    /// A lo que se sigue se le buscan subtítulos al llegar, si hay cuenta.
    pub subtitulos_solos: bool,
    /// En qué idioma se buscan los de fuera, si se ha elegido uno; sin nada, en los de la persona.
    pub buscar_en: Option<String>,
    /// Al acabar, el siguiente empieza solo.
    pub seguido: bool,
    /// El apagado de cada noche.
    pub noche: Noche,
}

/// Pararse solo cada noche.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Noche {
    /// Se pone solo al ver u oír algo de noche.
    pub siempre: bool,
    /// Minutos hasta que se para: los últimos que se eligieron.
    pub minutos: u64,
}

impl Default for Noche {
    fn default() -> Self {
        Self {
            siempre: false,
            minutos: 45,
        }
    }
}

impl Default for Gustos {
    fn default() -> Self {
        Self {
            salto: 10,
            salida: None,
            aspecto: Aspecto::default(),
            aspecto_propio: false,
            voces: Voces::default(),
            sin_tocar: false,
            subtitulos_solos: true,
            buscar_en: None,
            seguido: true,
            noche: Noche::default(),
        }
    }
}

impl Gustos {
    /// Lo que se salga de lo posible, a su sitio: el archivo de ajustes se puede tocar a mano.
    pub(crate) fn arreglar(&mut self) {
        if !super::mandos::SALTOS.contains(&self.salto) {
            self.salto = Self::default().salto;
        }
        self.noche.minutos = self.noche.minutos.clamp(1, 600);
        self.aspecto.opacidad = (self.aspecto.opacidad)
            .filter(|o| o.is_finite())
            .map(|o| o.clamp(*super::aspecto::OPACIDADES.start(), 100.0));
        let altura = &mut self.aspecto.altura;
        *altura = if altura.is_finite() {
            altura.clamp(
                *super::aspecto::ALTURAS.start(),
                *super::aspecto::ALTURAS.end(),
            )
        } else {
            100.0
        };
    }
}

/// Un panel abierto sobre la imagen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// Cómo se ven los subtítulos.
    Subtitulos,
    /// Cómo se ve la imagen.
    Imagen,
    /// Buscar subtítulos fuera.
    Traer,
}

/// Lo de ver que no es de un vídeo en concreto.
#[derive(Debug, Default)]
pub struct Cine {
    /// Lo que se está viendo no deja rastro.
    pub sin_apuntar: bool,
    /// Lo que se ve en la tele no ocupa la ventana: se está haciendo otra cosa, y lo suyo va en una barra.
    pub recogida: bool,
    /// El minuto que se está escribiendo.
    pub minuto: Option<TextEdit>,
    /// El panel abierto.
    pub panel: Option<Panel>,
    /// De cuáles se ha dicho ya que los colores no salen bien.
    pub(super) sin_sus_colores: std::collections::HashSet<std::path::PathBuf>,
    /// Lo que la persona tiene pedido en Accesibilidad de macOS.
    pub(super) del_mac: super::aspecto::DelMac,
    /// La lista de lo que viene después está a la vista.
    pub lista: bool,
    /// El gesto que está en marcha sobre la imagen.
    pub(super) rueda: super::rueda::Rueda,
    /// La que se lleva en la mano en la lista: cuál, de qué puesto y cuántos puntos.
    pub arrastre: Option<(u64, usize, f32)>,
    /// Con qué están hechos los archivos que se han mirado.
    pub tecnicas: super::tecnica::Tecnicas,
    /// Dónde están las cabeceras de los episodios que se han comparado.
    pub(super) cabeceras: super::tramos::Sabidos,
    /// Las de esos que se han sabido en privado: no se guardan ni al apagarla.
    pub(super) cabeceras_privadas: std::collections::HashSet<String>,
    /// La búsqueda de subtítulos.
    pub traer: super::traer::Traer,
    /// Lo que se ha copiado y falta dejar en el portapapeles.
    pub(super) copiado: Option<super::captura::Hecho>,
    /// El mando de juego, si hay alguno.
    pub(super) mando: super::mando::Mandos,
    /// Los vídeos que se ven en su propia ventana.
    pub otras: Vec<super::otras::Otra>,
    /// Se está atendiendo a uno de ellos.
    pub(super) en_otra: bool,
    /// Lo que viene después y cuándo se pasa.
    pub detras: Detras,
    /// Los idiomas de la persona, el preferido delante: sus pistas van las primeras.
    pub idiomas: super::Mios,
}

impl Cine {
    /// La persona ha tocado algo: sigue ahí.
    pub fn tocado(&mut self) {
        self.detras.tocado();
    }

    /// Hay algo delante que se queda con las teclas.
    pub fn delante(&self) -> bool {
        self.minuto.is_some() || self.panel.is_some() || self.lista
    }

    /// Cierra lo que haya encima de la imagen. Dice si había algo.
    pub(super) fn recoger(&mut self) -> bool {
        let habia = self.delante();
        self.minuto = None;
        self.panel = None;
        self.lista = false;
        habia
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_escrito_a_mano_vuelve_a_su_sitio() {
        let mut g: Gustos =
            serde_json::from_str(r#"{"salto":7,"aspecto":{"altura":-40.0,"color":[1,2,3]}}"#)
                .expect("se lee");
        g.arreglar();
        assert_eq!(g.salto, 10);
        assert_eq!(g.aspecto.color, [1, 2, 3]);
        assert_eq!(g.aspecto.altura, *super::super::aspecto::ALTURAS.start());
        assert!(g.seguido);
    }
}
