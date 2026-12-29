//! Lo que no cabe en la barra del vídeo: quién cede su sitio y dónde se encuentra después.
//!
//! La pausa, el sonido, los subtítulos, la audiodescripción y la pantalla completa no ceden nunca: con ellos se ve, se
//! oye y se entiende, y tienen que estar a un toque en cualquier ventana y con cualquier letra. Lo demás pasa al botón
//! «Más opciones», delante de lo que ya ofrece el botón derecho.

use rune::Tx;
use undaload_reproductor::Tipo;

use super::{
    VELOCIDADES, Viendo, abrir_panel_tele, ajenos, elegir_pista, mandos, nombradas,
    poner_velocidad, velocidad, velocidad_escrita,
};
use crate::icons;
use crate::menus::{self, Hoja, Linea, Sobre};
use crate::state::State;

/// El botón del que cuelga lo que ha cedido.
pub const BOTON: &str = "mas-controles";

const VELOCIDAD: &str = "velocidad:";
const PISTA: &str = "sonido:";
const DE_OTRO: &str = "sonido-de-otro";
const TELE: &str = "abrir-tele";

/// Un mando de la barra que puede ceder su sitio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cede {
    Flotante,
    Siguiente,
    Tele,
    Sonidos,
    Velocidad,
    /// Retroceder y adelantar, que van juntos.
    Saltos,
}

impl Cede {
    /// En el orden en que ceden: lo que más se usa, al final.
    const TODOS: [Self; 6] = [
        Self::Flotante,
        Self::Siguiente,
        Self::Tele,
        Self::Sonidos,
        Self::Velocidad,
        Self::Saltos,
    ];
}

/// Los que ceden para que los demás quepan en `libre`. `fijos` es lo que miden los que no ceden, `mas` el botón que hace
/// falta en cuanto cede uno, y `hay` lo que mide cada uno de los otros.
pub fn los_que_ceden(libre: f32, fijos: f32, mas: f32, hay: &[(Cede, f32)]) -> Vec<Cede> {
    let mut ocupan = fijos + hay.iter().map(|(_, ancho)| ancho).sum::<f32>();
    let mut fuera = Vec::new();
    if ocupan <= libre {
        return fuera;
    }
    ocupan += mas;
    for cual in Cede::TODOS {
        if ocupan <= libre {
            break;
        }
        if let Some((_, ancho)) = hay.iter().find(|(c, _)| *c == cual) {
            ocupan -= ancho;
            fuera.push(cual);
        }
    }
    fuera
}

/// Lo que han cedido, como líneas de un menú. Lo último en ceder es lo que más se usa: va primero.
fn lineas(s: &State, v: &Viendo, fuera: &[Cede]) -> Vec<Linea> {
    // Mientras se elige la tele no se cambia lo que lleva, como en la barra.
    let en_tele = v.en_la_tele();
    let eligiendo = v.tele.is_some() && !en_tele;
    let mut hay = Vec::new();
    for cual in fuera.iter().rev() {
        match cual {
            Cede::Saltos => {
                let suyos = [
                    ("cine-atras", &icons::RETROCEDER),
                    ("cine-adelante", &icons::ADELANTAR),
                ];
                hay.extend(
                    suyos
                        .into_iter()
                        .filter_map(|(id, icono)| Some(mandos::linea(s, id)?.icono(icono))),
                );
            }
            Cede::Siguiente => {
                hay.extend(mandos::linea(s, "cine-siguiente").map(|l| l.icono(&icons::SIGUIENTE)))
            }
            Cede::Flotante if !eligiendo => {
                hay.extend(mandos::linea(s, "cine-sacar").map(|l| l.icono(&icons::FLOTANTE)));
            }
            Cede::Tele => {
                let mut l = Linea::nueva(TELE, t!("Ver en la tele")).icono(&icons::TELE);
                if v.tele.is_some() {
                    l = l.marcada(true);
                }
                hay.push(l);
            }
            Cede::Velocidad if !eligiendo => {
                let actual = velocidad(s);
                let suyas = VELOCIDADES.iter().map(|&x| {
                    Linea::nueva(format!("{VELOCIDAD}{x}"), velocidad_escrita(x))
                        .marcada((x - actual).abs() < 0.01)
                });
                let mut l = Linea::nueva("velocidad", t!("Velocidad"));
                l.dentro = Some(Hoja::de(suyas.collect()));
                hay.push(l);
            }
            Cede::Sonidos if !eligiendo => {
                let pistas =
                    nombradas(v, Tipo::Audio, &s.cine.idiomas)
                        .into_iter()
                        .map(|(p, nombre)| {
                            Linea::nueva(format!("{PISTA}{}", p.id), nombre).marcada(p.puesta)
                        });
                let desfase = ["cine-desfase-antes", "cine-desfase"]
                    .into_iter()
                    .filter(|_| v.enviable() && !en_tele)
                    .filter_map(|id| mandos::linea(s, id));
                let de_otro =
                    ajenos::se_puede(v).then(|| Linea::nueva(DE_OTRO, t!("De otro archivo…")));
                let mut l = Linea::nueva("sonido", t!("Sonido")).icono(&icons::PISTAS);
                l.dentro = Some(Hoja::con_grupos(vec![
                    pistas.collect(),
                    desfase.collect(),
                    de_otro.into_iter().collect(),
                ]));
                hay.push(l);
            }
            Cede::Flotante | Cede::Velocidad | Cede::Sonidos => {}
        }
    }
    hay
}

/// Quita de un menú las líneas que ya están en otro sitio.
fn quitar(hoja: &mut Hoja, repetidas: &[String]) {
    for grupo in &mut hoja.grupos {
        grupo.retain(|l| !repetidas.contains(&l.id));
        for dentro in grupo.iter_mut().filter_map(|l| l.dentro.as_mut()) {
            quitar(dentro, repetidas);
        }
    }
    hoja.grupos.retain(|g| !g.is_empty());
}

/// El menú del botón: lo que ha cedido y, detrás, lo mismo que el botón derecho.
fn hoja(s: &State, fuera: &[Cede]) -> Option<Hoja> {
    let suyas = lineas(s, s.viendo.as_ref()?, fuera);
    let mut hoja = menus::hoja(s, &Sobre::Cine);
    let repetidas: Vec<String> = suyas.iter().map(|l| l.id.clone()).collect();
    quitar(&mut hoja, &repetidas);
    if !suyas.is_empty() {
        hoja.grupos.insert(0, suyas);
    }
    Some(hoja)
}

/// Abre el menú de «Más opciones», colgando de su botón.
pub fn abrir(s: &mut State, fuera: &[Cede], tx: &mut Tx) {
    let Some(hoja) = hoja(s, fuera) else { return };
    s.cine.tocado();
    menus::abrir_hoja(s, hoja, BOTON, tx, elegir);
}

fn elegir(s: &mut State, orden: &str, tx: &mut Tx) {
    if let Some(cual) = orden.strip_prefix(VELOCIDAD) {
        if let Ok(cual) = cual.parse() {
            poner_velocidad(s, cual);
        }
    } else if let Some(id) = orden.strip_prefix(PISTA) {
        if let Ok(id) = id.parse() {
            elegir_pista(s, Tipo::Audio, Some(id));
        }
    } else if orden == DE_OTRO {
        ajenos::elegir(s, Tipo::Audio, tx);
    } else if orden == TELE {
        abrir_panel_tele(s);
    } else {
        mandos::elegir(s, orden, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAY: [(Cede, f32); 6] = [
        (Cede::Saltos, 60.0),
        (Cede::Sonidos, 30.0),
        (Cede::Velocidad, 46.0),
        (Cede::Tele, 30.0),
        (Cede::Siguiente, 30.0),
        (Cede::Flotante, 30.0),
    ];

    /// Si caben todos no cede nadie, y si no, solo los justos, contando el botón que hace falta para encontrarlos.
    #[test]
    fn ceden_los_justos_y_por_su_orden() {
        assert!(los_que_ceden(400.0, 174.0, 30.0, &HAY).is_empty());
        // Con quitar uno no basta: su sitio se lo queda el botón nuevo.
        assert_eq!(
            los_que_ceden(399.0, 174.0, 30.0, &HAY),
            [Cede::Flotante, Cede::Siguiente]
        );
        assert_eq!(los_que_ceden(0.0, 174.0, 30.0, &HAY), Cede::TODOS);
        // Lo que no está no cede.
        assert_eq!(
            los_que_ceden(200.0, 174.0, 30.0, &[(Cede::Tele, 30.0)]),
            [Cede::Tele]
        );
    }

    /// Lo que cede no se pierde: está en el menú una sola vez, y sin que dos líneas se llamen igual por dentro.
    #[test]
    fn lo_que_cede_esta_en_el_menu() {
        let mut s = State::default();
        crate::escenas::reproductor(&mut s);
        let hoja = hoja(&s, &Cede::TODOS).expect("se ve algo");
        hoja.para_macos()
            .validate(&mut Default::default())
            .expect("sin repetir");
        let primeras: Vec<&str> = hoja.grupos[0].iter().map(|l| l.id.as_str()).collect();
        for id in ["cine-atras", "cine-adelante", "velocidad", "sonido", TELE] {
            assert!(primeras.contains(&id), "{id}: {primeras:?}");
        }
        assert!(hoja.buscar(&format!("{VELOCIDAD}1.5")).is_some());
        let pistas = s.viendo.as_ref().expect("abierto").de(Tipo::Audio).count();
        let sonido = hoja.grupos[0]
            .iter()
            .find(|l| l.id == "sonido")
            .and_then(|l| l.dentro.as_ref())
            .expect("con sus pistas");
        assert_eq!(sonido.grupos[0].len(), pistas);
    }
}
