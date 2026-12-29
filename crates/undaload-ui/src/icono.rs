//! El icono de la app: cuál se ha elegido y cómo se pone en el Dock.
//!
//! El de serie va en el paquete en el formato por capas de Apple, y macOS le pone el brillo, la sombra y
//! sus versiones oscura, teñida y transparente. El otro se cambia con la app abierta. Lo que enseña el
//! Finder no se toca: escribir en el paquete rompería su firma. Los dibujos salen de `scripts/icono.py`.

use std::sync::LazyLock;

use rune::Pixels;

use crate::runtime;
use crate::state::State;

/// Un icono de los que se pueden elegir.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Icono {
    /// La ola de la marea, hecha de puntos.
    #[default]
    Puntos,
    /// La ola lisa, en verde agua.
    Lisa,
}

impl Icono {
    /// Todos, en el orden en que se ofrecen.
    pub const TODOS: [Self; 2] = [Self::Puntos, Self::Lisa];

    /// Identificador con que se guarda.
    pub fn id(self) -> &'static str {
        match self {
            Self::Puntos => "puntos",
            Self::Lisa => "lisa",
        }
    }

    /// Nombre visible.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Puntos => t!("Ola de puntos"),
            Self::Lisa => t!("Ola lisa"),
        }
    }

    /// El guardado con ese identificador.
    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|i| i.id() == id)
    }

    /// El elegido.
    pub fn de(s: &State) -> Self {
        Self::de_id(&s.preferencias.icono).unwrap_or_default()
    }

    /// Un solo tamaño, 256 píxeles: el de la muestra.
    pub(crate) fn png(self) -> &'static [u8] {
        match self {
            Self::Puntos => include_bytes!("../../../assets/icono-puntos.png"),
            Self::Lisa => include_bytes!("../../../assets/icono-lisa.png"),
        }
    }

    /// La muestra de Ajustes.
    pub fn muestra(self) -> &'static Pixels {
        static MUESTRAS: LazyLock<[Pixels; 2]> = LazyLock::new(|| {
            Icono::TODOS.map(|i| {
                let imagen = rune::image::png_rgba8(i.png()).expect("la muestra es un PNG");
                let (ancho, alto) = imagen.dimensions();
                Pixels::from_rgba(ancho, alto, imagen.into_raw())
            })
        });
        &MUESTRAS[self as usize]
    }

    /// Lo que se pone en el Dock; nada si es el que ya lleva el paquete.
    pub(crate) fn imagen(self, empaquetada: bool) -> Option<&'static [u8]> {
        match self {
            Self::Puntos if empaquetada => None,
            // En desarrollo la app no va en su paquete y el Dock enseñaría un icono genérico.
            Self::Puntos => Some(self.png()),
            // Con un dibujo por tamaño.
            Self::Lisa => Some(include_bytes!("../../../design/icons/OlaLisa.icns")),
        }
    }
}

/// Lo pone al arrancar, antes de que haya Dock que pintar.
pub(crate) fn al_arrancar(icono: Icono) {
    use rune::AppIcon;
    let elegido = icono
        .imagen(crate::sistema::empaquetada())
        .map_or(AppIcon::Bundle, |b| AppIcon::Image(b.to_vec()));
    if let Err(e) = rune::set_app_icon_choice(elegido) {
        undaload_sistema::diario::anotar("icono", e);
    }
}

/// Lo cambia, lo guarda y contesta donde se ha pulsado.
pub(crate) fn elegir(s: &mut State, icono: Icono) {
    if Icono::de(s) == icono {
        return;
    }
    runtime::preferir(s, |p| p.icono = icono.id().to_owned());
    s.brillos.gotear();
    crate::dock::cambiar(s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_guarda_y_uno_desconocido_es_el_de_serie() {
        let mut s = State::default();
        assert_eq!(Icono::de(&s), Icono::Puntos);
        elegir(&mut s, Icono::Lisa);
        assert_eq!(s.preferencias.icono, "lisa");
        let guardado = serde_json::to_string(&s.preferencias).expect("json");
        s.preferencias = serde_json::from_str(&guardado).expect("vuelve");
        assert_eq!(Icono::de(&s), Icono::Lisa);
        s.preferencias.icono = "de otra versión".into();
        assert_eq!(Icono::de(&s), Icono::Puntos);
        // Quien viene de una versión sin este ajuste.
        let antes: crate::preferencias::Preferencias = serde_json::from_str("{}").expect("json");
        assert_eq!(antes.icono, "puntos");
    }

    #[test]
    fn el_de_serie_se_deja_en_manos_de_macos() {
        assert!(Icono::Puntos.imagen(true).is_none());
        for (icono, empaquetada) in [
            (Icono::Puntos, false),
            (Icono::Lisa, false),
            (Icono::Lisa, true),
        ] {
            let datos = icono.imagen(empaquetada).expect("lleva imagen");
            assert!(crate::dock::leer(datos).is_some(), "{icono:?}");
        }
        for icono in Icono::TODOS {
            assert_eq!(icono.muestra().size(), (256, 256));
        }
    }

    /// Cada `.icns` lleva los diez tamaños de macOS, y cada uno mide lo que dice.
    #[test]
    fn los_icns_llevan_un_dibujo_por_tamano() {
        let entero = |b: &[u8]| u32::from_be_bytes(b[..4].try_into().expect("cuatro"));
        for datos in [
            &include_bytes!("../../../design/icons/OlaDePuntos.icns")[..],
            include_bytes!("../../../design/icons/OlaLisa.icns"),
        ] {
            assert_eq!(&datos[..4], b"icns");
            assert_eq!(entero(&datos[4..]) as usize, datos.len());
            let (mut k, mut clases) = (8, Vec::new());
            while k < datos.len() {
                let largo = entero(&datos[k + 4..]) as usize;
                let dentro = &datos[k + 8..k + largo];
                let lado = match &datos[k..k + 4] {
                    b"ic04" => 16,
                    b"ic05" | b"ic11" => 32,
                    b"ic12" => 64,
                    b"ic07" => 128,
                    b"ic08" | b"ic13" => 256,
                    b"ic09" | b"ic14" => 512,
                    b"ic10" => 1024,
                    otra => panic!("clase {otra:?}"),
                };
                if dentro.starts_with(b"ARGB") {
                    assert!(lado <= 32);
                } else {
                    assert_eq!([entero(&dentro[16..]), entero(&dentro[20..])], [lado, lado]);
                }
                clases.push(datos[k..k + 4].to_vec());
                k += largo;
            }
            clases.sort();
            clases.dedup();
            assert_eq!(clases.len(), 10);
        }
    }

    /// Los iconos por capas son trazados: ni una imagen, ni un círculo, que macOS ajusta al píxel y
    /// borra los pequeños.
    #[test]
    fn las_capas_son_vectores() {
        let raiz = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/icons");
        for (nombre, capas) in [("OlaDePuntos", 2), ("OlaLisa", 4)] {
            let carpeta = format!("{raiz}/{nombre}.icon");
            let ficha = std::fs::read_to_string(format!("{carpeta}/icon.json")).expect("ficha");
            let mut vistas = 0;
            for archivo in std::fs::read_dir(format!("{carpeta}/Assets")).expect("capas") {
                let ruta = archivo.expect("capa").path();
                let suyo = ruta
                    .file_name()
                    .expect("nombre")
                    .to_string_lossy()
                    .into_owned();
                assert!(suyo.ends_with(".svg"), "{suyo} no es un vector");
                assert!(ficha.contains(&format!("\"{suyo}\"")), "{suyo} no se usa");
                let svg = std::fs::read_to_string(&ruta).expect("svg");
                assert!(
                    !svg.contains("<image") && !svg.contains("<circle"),
                    "{suyo}"
                );
                vistas += 1;
            }
            assert_eq!(vistas, capas, "{nombre}");
        }
    }
}
