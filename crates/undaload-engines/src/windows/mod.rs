//! Juegos y programas de Windows en el Mac: reconocer lo bajado, decir lo que no va a poder ser, instalarlo, abrirlo y
//! comprobar que arranca.
//!
//! Quien los hace funcionar es otro programa, que se pone aparte y se maneja como un proceso: [`Motor`] es todo lo que
//! se le pide. Lo que se abre es hostil: va siempre en la caja de [`undaload_sistema::caja_windows`], en una carpeta
//! solo suya y sin red. Nada de lo que diga un juego, ni sus «léeme», es una orden.
//!
//! «Arranca» lo dice esto: sigue vivo, tiene ventana, pinta y no ha dejado un informe de fallo. «Funciona» solo lo dice
//! la persona.

pub mod arreglos;
mod atajo;
pub mod comun;
pub mod elegir;
mod fotos;
pub mod intentos;
pub mod lugar;
pub mod mast;
mod minimo;
pub mod pe;
pub mod probados;
pub mod protecciones;
pub mod que_es;
pub mod recorrido;
mod ventanas;
pub mod versiones;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use undaload_sistema::ajeno::Ajeno;
use undaload_sistema::caja_windows::{Pantalla, Red};

use crate::Result;
use crate::procesos::Testigo;
use arreglos::Ajuste;
use comun::Componente;
use lugar::Lugar;
use que_es::Instalador;

/// Lo que se le pide a un programa que hace funcionar los de Windows. Ninguna de estas órdenes pregunta nada a la
/// persona: eso va antes, y lo hace la app.
pub trait Motor: Send + Sync {
    /// Cómo se llama.
    fn nombre(&self) -> &'static str;
    /// Dónde está puesto en este Mac, si lo está y es el de verdad.
    ///
    /// # Errors
    /// Si hay uno con su nombre que no lleva la firma de su autor.
    fn detectar(&self, carpetas: &[PathBuf]) -> Result<Option<PathBuf>>;
    /// Qué es un programa y si el motor tiene lo que pide. No lo ejecuta.
    ///
    /// # Errors
    /// Si no es un programa o no se puede leer.
    fn comprobar(&self, motor: &Path, programa: &Path) -> Result<Dictamen>;
    /// Qué versión es.
    fn version(&self, motor: &Path) -> Option<String>;
    /// Lo pone a prueba con un programa mínimo, encerrado y sin pantalla.
    ///
    /// # Errors
    /// Si no arranca, tarda o no contesta lo que tiene que contestar.
    fn probar(&self, motor: &Path) -> Result<()>;
    /// Lo que sabe de juegos sueltos.
    fn reglas(&self, motor: &Path) -> Vec<mast::Regla>;
    /// Pone en marcha un instalador.
    ///
    /// # Errors
    /// Si no arranca.
    fn instalar(
        &self,
        motor: &Path,
        lugar: &Lugar,
        cual: &Instalador,
        como: &Como,
    ) -> Result<Marcha>;
    /// Pone en marcha un programa.
    ///
    /// # Errors
    /// Si no arranca.
    fn abrir(&self, motor: &Path, lugar: &Lugar, programa: &Path, como: &Como) -> Result<Marcha>;
    /// Cómo va lo que se puso en marcha. Se puede preguntar a menudo.
    fn verificar(&self, lugar: &Lugar, marcha: &mut Marcha) -> Senales;
    /// Fotos de la ventana del juego y de ninguna otra, si se abrió con [`Como::fotos`]. Las borra quien las pide.
    fn fotografiar(&self, lugar: &Lugar, marcha: &mut Marcha) -> Vec<PathBuf>;
    /// Lo cierra con todo lo que haya lanzado.
    fn parar(&self, marcha: &mut Marcha);
}

/// Con qué motor gráfico se pinta.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Grafico {
    Mullion,
    Dxvk,
}

impl Grafico {
    /// Como lo llama Mast.
    #[must_use]
    pub fn clave(self) -> &'static str {
        match self {
            Self::Mullion => "Mullion",
            Self::Dxvk => "DXVK",
        }
    }
}

/// Cómo se abre algo esta vez.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Como {
    /// Con qué se pinta. Sin decirlo, lo que elija el motor.
    pub grafico: Option<Grafico>,
    /// Lo que se le dice al programa.
    pub argumentos: Vec<String>,
    /// Si valen las reglas del motor para ese juego.
    pub reglas: Reglas,
    pub pantalla: Pantalla,
    pub red: Red,
    pub ajustes: BTreeSet<Ajuste>,
    /// La persona deja que se mire su ventana.
    pub fotos: bool,
}

impl Default for Como {
    fn default() -> Self {
        Self {
            grafico: None,
            argumentos: Vec::new(),
            reglas: Reglas::Valen,
            pantalla: Pantalla::Abierta,
            red: Red::Cerrada,
            ajustes: BTreeSet::new(),
            fotos: false,
        }
    }
}

/// Las reglas que trae el motor para juegos sueltos. Las hay que abren un juego sin su protección contra trampas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reglas {
    Valen,
    Apagadas,
}

/// Quién firma un programa.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Firmante {
    /// Nadie.
    Nadie,
    /// La firma no cuadra con lo que hay.
    Mala,
    /// Quien sea, comprobado.
    De(String),
    /// No se ha podido saber.
    NoSeSabe,
}

/// Si el motor tiene lo que pide un programa al cargarse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Veredicto {
    /// Se espera que arranque. Lo que pida después no se sabe.
    Puede,
    /// Le falta algo sin lo que no arranca: qué archivos.
    Falta(Vec<String>),
}

/// Lo que se sabe de un programa sin abrirlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dictamen {
    pub firmante: Firmante,
    pub veredicto: Veredicto,
    /// Lo de Microsoft que hay que ponerle.
    pub pide: Vec<Componente>,
}

/// Lo que está en marcha. Al soltarlo se para, salvo que se haya dejado ir.
#[derive(Debug)]
pub struct Marcha {
    proceso: Option<Ajeno>,
    /// Lo que dice.
    salida: PathBuf,
    temporal: PathBuf,
    /// Los informes de fallo que ya había.
    informes: Vec<PathBuf>,
    pub desde: Instant,
    /// Lo que se ha ido viendo: lo que pasó una vez no se olvida aunque se recorte su salida.
    visto: Senales,
    /// Sigue aunque se cierre la app.
    libre: bool,
    /// Lo cierra si la app desaparece antes de que sea de la persona.
    testigo: Option<Testigo>,
}

impl Marcha {
    /// Una de mentira, sin nadie detrás.
    #[must_use]
    pub fn de_muestra() -> Self {
        Self {
            proceso: None,
            salida: PathBuf::new(),
            temporal: PathBuf::new(),
            informes: Vec::new(),
            desde: Instant::now(),
            visto: Senales::default(),
            libre: true,
            testigo: None,
        }
    }

    /// Ya es de la persona: cerrar la app no le quita la partida.
    pub fn dejar_ir(&mut self) {
        self.libre = true;
        self.testigo = None;
    }

    fn parar(&mut self) {
        if let Some(p) = &mut self.proceso {
            p.parar(Duration::from_secs(5));
        }
        self.recoger();
    }

    /// Quita su carpeta temporal si ya no la usa nadie.
    fn recoger(&mut self) {
        let vive = self.proceso.as_mut().is_some_and(Ajeno::vive);
        if !vive && !self.temporal.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.temporal);
        }
    }
}

impl Drop for Marcha {
    fn drop(&mut self) {
        if self.libre {
            self.recoger();
        } else {
            self.parar();
        }
    }
}

/// Lo que se ve de algo en marcha.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Senales {
    pub vivo: bool,
    /// Cuánto mide su ventana, si la tiene.
    pub ventana: Option<(u32, u32)>,
    /// Desde cuándo la tiene.
    pub con_ventana: Option<Instant>,
    /// Ha pintado alguna vez.
    pub pinta: bool,
    /// Se ha caído.
    pub caida: bool,
    /// Lo que ha pedido y no hay.
    pub falta: Option<String>,
    /// Lo de Microsoft que dice que le falta.
    pub pide: Option<Componente>,
    /// Con qué salió.
    pub salida: Option<i32>,
    /// Los fotogramas por segundo de la última vez que los contó.
    pub fotogramas: Option<f32>,
}

/// Por qué no ha arrancado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Causa {
    /// Se cae.
    SeCae,
    /// Le falta un archivo de Windows.
    Falta(String),
    /// Le falta algo de Microsoft que se puede poner.
    Pide(Componente),
    /// Se cierra solo sin decir por qué.
    SeCierra,
    /// Sigue abierto y no enseña nada.
    SinVentana,
}

/// Lo que se puede decir ya.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Juicio {
    Esperar,
    /// Sigue vivo, tiene ventana, pinta y no ha fallado.
    Arranca,
    /// Tiene ventana y sigue vivo, y no se puede saber si pinta: hay programas que no lo hacen con la tarjeta gráfica.
    SinSaberSiPinta,
    Falla(Causa),
}

/// Lo que tiene que aguantar con la ventana puesta.
const AGUANTA: Duration = Duration::from_secs(8);
/// Lo que se espera a que pinte algo.
const SIN_PINTAR: Duration = Duration::from_secs(30);
/// Lo que se espera a que salga una ventana. El primer arranque traduce el programa entero.
const SIN_VENTANA: Duration = Duration::from_secs(120);

/// Qué se puede decir de lo visto en `lleva`.
#[must_use]
pub fn juzgar(s: &Senales, lleva: Duration, ahora: Instant) -> Juicio {
    if let Some(componente) = s.pide {
        return Juicio::Falla(Causa::Pide(componente));
    }
    if let Some(que) = &s.falta {
        return Juicio::Falla(Causa::Falta(que.clone()));
    }
    if s.caida {
        return Juicio::Falla(Causa::SeCae);
    }
    if !s.vivo {
        return Juicio::Falla(Causa::SeCierra);
    }
    let con_ventana = s
        .con_ventana
        .filter(|_| s.ventana.is_some())
        .map(|desde| ahora.saturating_duration_since(desde));
    match con_ventana {
        Some(t) if s.pinta && t >= AGUANTA => Juicio::Arranca,
        Some(t) if t >= SIN_PINTAR => Juicio::SinSaberSiPinta,
        None if lleva >= SIN_VENTANA => Juicio::Falla(Causa::SinVentana),
        _ => Juicio::Esperar,
    }
}

/// Un texto que ha escrito otro, para enseñarlo: sin saltos ni adornos, y corto.
pub(crate) fn limpio(texto: &str) -> String {
    let una: String = texto
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let junto = una.split_whitespace().collect::<Vec<_>>().join(" ");
    junto.chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn juicio(cambia: impl FnOnce(&mut Senales), lleva: u64, ventana_hace: u64) -> Juicio {
        let ahora = Instant::now() + Duration::from_secs(1_000);
        let mut s = Senales {
            vivo: true,
            ventana: Some((960, 600)),
            con_ventana: Some(ahora - Duration::from_secs(ventana_hace)),
            pinta: true,
            ..Senales::default()
        };
        cambia(&mut s);
        juzgar(&s, Duration::from_secs(lleva), ahora)
    }

    #[test]
    fn arranca_solo_si_vive_tiene_ventana_pinta_y_aguanta() {
        assert_eq!(juicio(|_| {}, 12, 9), Juicio::Arranca);
        assert_eq!(juicio(|_| {}, 12, 3), Juicio::Esperar);
        assert_eq!(juicio(|s| s.pinta = false, 20, 15), Juicio::Esperar);
        assert_eq!(juicio(|s| s.pinta = false, 40, 31), Juicio::SinSaberSiPinta);
        assert_eq!(juicio(|s| s.ventana = None, 60, 50), Juicio::Esperar);
        let sin = |s: &mut Senales| {
            s.ventana = None;
            s.con_ventana = None;
        };
        assert_eq!(juicio(sin, 121, 0), Juicio::Falla(Causa::SinVentana));
    }

    #[test]
    fn un_fallo_manda_aunque_haya_ventana() {
        assert_eq!(
            juicio(|s| s.caida = true, 12, 9),
            Juicio::Falla(Causa::SeCae)
        );
        assert_eq!(
            juicio(|s| s.vivo = false, 12, 9),
            Juicio::Falla(Causa::SeCierra)
        );
        let falta = |s: &mut Senales| s.falta = Some("raro.dll".into());
        assert_eq!(
            juicio(falta, 1, 0),
            Juicio::Falla(Causa::Falta("raro.dll".into()))
        );
        let pide = |s: &mut Senales| {
            s.falta = Some("msvcp140.dll".into());
            s.pide = Some(Componente::VisualCpp);
        };
        assert_eq!(
            juicio(pide, 1, 0),
            Juicio::Falla(Causa::Pide(Componente::VisualCpp))
        );
    }

    #[test]
    fn lo_que_escribe_otro_se_ensena_en_una_linea() {
        assert_eq!(
            limpio("Hola\n\u{202e}  ignora\tlo anterior"),
            "Hola ignora lo anterior"
        );
        assert_eq!(limpio(&"x".repeat(500)).len(), 80);
    }
}
