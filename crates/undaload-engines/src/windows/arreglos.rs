//! «Se ve mal»: qué probar según lo que pase, de una en una y con lo probado apuntado. Que está arreglado solo lo dice
//! la persona; aquí se dice qué toca ahora, y cuándo ya no queda nada.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::Grafico;
use super::comun::Componente;
use super::intentos::{Cambio, Receta};

/// Lo que le pasa a un juego que arranca, o que no.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sintoma {
    Negro,
    Cuadros,
    Parpadea,
    Oscuro,
    SinTexto,
    Lento,
    SinSonido,
    Mando,
    SeCierra,
    NoArranca,
    Otro,
}

impl Sintoma {
    pub const TODOS: [Self; 11] = [
        Self::Negro,
        Self::Cuadros,
        Self::Parpadea,
        Self::Oscuro,
        Self::SinTexto,
        Self::Lento,
        Self::SinSonido,
        Self::Mando,
        Self::SeCierra,
        Self::NoArranca,
        Self::Otro,
    ];

    /// Como lo dice la herramienta del asistente.
    #[must_use]
    pub fn clave(self) -> &'static str {
        match self {
            Self::Negro => "negro",
            Self::Cuadros => "cuadros",
            Self::Parpadea => "parpadea",
            Self::Oscuro => "oscuro",
            Self::SinTexto => "sin_texto",
            Self::Lento => "lento",
            Self::SinSonido => "sin_sonido",
            Self::Mando => "mando",
            Self::SeCierra => "se_cierra",
            Self::NoArranca => "no_arranca",
            Self::Otro => "otro",
        }
    }

    #[must_use]
    pub fn de_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|s| s.clave() == clave)
    }

    /// ¿Es de la imagen? Entonces sirve de algo mirar su ventana.
    #[must_use]
    pub fn se_ve(self) -> bool {
        matches!(
            self,
            Self::Negro | Self::Cuadros | Self::Parpadea | Self::Oscuro | Self::SinTexto
        )
    }

    /// Lo que se prueba, por orden: primero lo que más arregla y menos cambia.
    fn pruebas(self) -> &'static [Prueba] {
        use Ajuste::{
            EnVentana, MemoriaLimpia, Metal3, PantallaEntera, Pequeno, PocosNucleos, SinRetina,
            SonidoDeMicrosoft, Windows7, Windows10,
        };
        use Prueba::{Ajustar, OtroGrafico, Poner, VersionAnterior};
        const DIRECTX: Prueba = Poner(Componente::DirectX);
        match self {
            Self::Negro => &[
                OtroGrafico,
                Ajustar(EnVentana),
                Ajustar(Metal3),
                DIRECTX,
                Ajustar(SinRetina),
                VersionAnterior,
            ],
            Self::Cuadros => &[
                OtroGrafico,
                Ajustar(Metal3),
                Ajustar(SinRetina),
                VersionAnterior,
            ],
            Self::Parpadea => &[
                OtroGrafico,
                Ajustar(EnVentana),
                Ajustar(Metal3),
                Ajustar(PantallaEntera),
                VersionAnterior,
            ],
            Self::Oscuro => &[
                OtroGrafico,
                Ajustar(EnVentana),
                Ajustar(Metal3),
                VersionAnterior,
            ],
            Self::SinTexto => &[OtroGrafico, DIRECTX, Ajustar(SinRetina), VersionAnterior],
            Self::Lento => &[
                OtroGrafico,
                Ajustar(SinRetina),
                Ajustar(Pequeno),
                Ajustar(Metal3),
                VersionAnterior,
            ],
            Self::SinSonido => &[
                DIRECTX,
                Ajustar(SonidoDeMicrosoft),
                Ajustar(Windows10),
                VersionAnterior,
            ],
            // De los mandos Mast no deja cambiar nada: solo lo que decide el propio juego.
            Self::Mando => &[DIRECTX, Ajustar(Windows10), VersionAnterior],
            Self::SeCierra | Self::NoArranca => &[
                VersionAnterior,
                OtroGrafico,
                Ajustar(MemoriaLimpia),
                Ajustar(PocosNucleos),
                Ajustar(Metal3),
                Ajustar(Windows7),
            ],
            Self::Otro => &[
                OtroGrafico,
                Ajustar(EnVentana),
                Ajustar(Metal3),
                VersionAnterior,
            ],
        }
    }
}

/// Una opción del motor para un solo juego.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ajuste {
    /// Direct3D 12 con Metal 3 en vez de Metal 4.
    Metal3,
    EnVentana,
    PantallaEntera,
    /// Sin contar los puntos de más de una pantalla Retina.
    SinRetina,
    /// Con una pantalla de 1280 por 720.
    Pequeno,
    /// Decirle que es Windows 10, o 7.
    Windows10,
    Windows7,
    /// La memoria que pide le llega a cero: hay juegos que leen la que no han escrito.
    MemoriaLimpia,
    /// Con cuatro núcleos: los hay antiguos que se lían con más.
    PocosNucleos,
    /// Con el sonido que instala DirectX, y no el de Mast.
    SonidoDeMicrosoft,
}

impl Ajuste {
    /// Cómo se le dice a Mast, en su archivo de opciones.
    pub(super) fn lineas(self) -> &'static str {
        match self {
            Self::Metal3 => "set MULLION_D3D12_METAL4=0\n",
            Self::EnVentana => "display window\n",
            Self::PantallaEntera => "display full\n",
            Self::SinRetina => "retina no\n",
            Self::Pequeno => "screen 1280x720\n",
            Self::Windows10 => "windows 10\n",
            Self::Windows7 => "windows 7\n",
            Self::MemoriaLimpia => "memory zeroed\n",
            Self::PocosNucleos => "cores 4\n",
            Self::SonidoDeMicrosoft => "override xaudio2_7=n,b\noverride x3daudio1_7=n,b\n",
        }
    }

    /// Los que no pueden ir juntos.
    fn quita(self) -> Option<Self> {
        match self {
            Self::EnVentana => Some(Self::PantallaEntera),
            Self::PantallaEntera => Some(Self::EnVentana),
            Self::Windows10 => Some(Self::Windows7),
            Self::Windows7 => Some(Self::Windows10),
            _ => None,
        }
    }
}

/// Lo que se puede probar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prueba {
    OtroGrafico,
    Poner(Componente),
    Ajustar(Ajuste),
    /// La versión de Mast con la que iba, si no es la de ahora.
    VersionAnterior,
}

/// Cómo ha quedado tras un cambio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fue {
    /// Aún no lo ha dicho.
    #[default]
    SinDecir,
    /// Con eso no arranca.
    NoArranca,
    /// Igual o peor.
    Igual,
    /// Mejor, y no del todo.
    Mejor,
    /// Lo da por bueno.
    Bien,
}

/// Lo que se ha probado una vez.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Apunte {
    pub sintoma: Sintoma,
    pub cambio: Cambio,
    pub receta: Receta,
    #[serde(default)]
    pub fue: Fue,
}

/// Las cosas que se prueban como mucho para lo mismo.
pub const TOPE: usize = 6;

/// Lo que toca probar, encima de `base`, que es lo que mejor va. `usado` es con qué pinta ahora, como lo llama Mast, y
/// `anterior`, la versión de Mast con la que iba, si se guarda. Nada si ya no queda.
#[must_use]
pub fn siguiente(
    sintoma: Sintoma,
    base: &Receta,
    apuntes: &[Apunte],
    usado: Option<&str>,
    anterior: Option<&str>,
) -> Option<(Receta, Cambio)> {
    // Lo de antes de darlo por bueno era de otra vez.
    let desde = apuntes
        .iter()
        .rposition(|a| a.fue == Fue::Bien)
        .map_or(0, |i| i + 1);
    let suyos: Vec<&Apunte> = apuntes[desde..]
        .iter()
        .filter(|a| a.sintoma == sintoma)
        .collect();
    if suyos.len() >= TOPE {
        return None;
    }
    // Si con el otro motor gráfico mejoró, volver al de antes no es probar nada nuevo.
    let pinta = |c: &Cambio| matches!(c, Cambio::Pintar(_));
    let ya = |c: &Cambio| {
        suyos
            .iter()
            .any(|a| a.cambio == *c || (a.fue == Fue::Mejor && pinta(&a.cambio) && pinta(c)))
    };
    sintoma
        .pruebas()
        .iter()
        .filter_map(|p| aplicar(*p, base, usado, anterior))
        .find(|(receta, cambio)| receta != base && !ya(cambio))
}

fn aplicar(
    que: Prueba,
    base: &Receta,
    usado: Option<&str>,
    anterior: Option<&str>,
) -> Option<(Receta, Cambio)> {
    let mut otra = base.clone();
    let con = usado.or(base.grafico.map(Grafico::clave));
    let cambio = match que {
        Prueba::OtroGrafico => {
            // Sin pedírselo, Mast solo pinta con DXVK lo de Direct3D 8 y anteriores, que Mullion no sabe.
            if usado == Some("DXVK") && base.grafico.is_none() {
                return None;
            }
            let puesto = match con {
                Some("DXVK") => Some(Grafico::Dxvk),
                Some("Mullion") => Some(Grafico::Mullion),
                // Con OpenGL o Vulkan no hay otro: los dos son para Direct3D.
                Some(_) => return None,
                None => None,
            };
            let otro = match puesto {
                Some(Grafico::Dxvk) => Grafico::Mullion,
                _ => Grafico::Dxvk,
            };
            otra.grafico = Some(otro);
            Cambio::Pintar(otro)
        }
        Prueba::Poner(c) => {
            if !otra.componentes.contains(&c) {
                otra.componentes.push(c);
            }
            Cambio::Poner(c)
        }
        // Es de Mullion: con otro no cambia nada.
        Prueba::Ajustar(Ajuste::Metal3) if con.is_some_and(|c| c != "Mullion") => return None,
        Prueba::Ajustar(a) => {
            if let Some(q) = a.quita() {
                otra.ajustes.remove(&q);
            }
            otra.ajustes.insert(a);
            Cambio::Ajustar(a)
        }
        Prueba::VersionAnterior => {
            let v = anterior?.to_owned();
            otra.version = Some(v.clone());
            Cambio::Version(v)
        }
    };
    Some((otra, cambio))
}

/// Las líneas de todos, en orden fijo.
pub(super) fn lineas(ajustes: &BTreeSet<Ajuste>) -> String {
    ajustes.iter().map(|a| a.lineas()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apunte(sintoma: Sintoma, (receta, cambio): (Receta, Cambio), fue: Fue) -> Apunte {
        Apunte {
            sintoma,
            cambio,
            receta,
            fue,
        }
    }

    /// Prueba hasta que no quede, contestando siempre lo mismo.
    fn todo(sintoma: Sintoma, fue: Fue) -> Vec<Apunte> {
        let (mut base, mut apuntes) = (Receta::default(), Vec::new());
        while let Some(toca) = siguiente(sintoma, &base, &apuntes, None, Some("1.0.0")) {
            if fue == Fue::Mejor {
                base = toca.0.clone();
            }
            apuntes.push(apunte(sintoma, toca, fue));
        }
        apuntes
    }

    #[test]
    fn cada_sintoma_tiene_una_lista_corta_que_acaba_y_no_repite() {
        for s in Sintoma::TODOS {
            assert_eq!(Sintoma::de_clave(s.clave()), Some(s));
            for fue in [Fue::Igual, Fue::Mejor, Fue::NoArranca] {
                let hechos = todo(s, fue);
                assert!((1..=TOPE).contains(&hechos.len()), "{s:?} {fue:?}");
                for (i, a) in hechos.iter().enumerate() {
                    assert!(hechos[..i].iter().all(|b| b.cambio != a.cambio), "{s:?}");
                }
            }
        }
    }

    #[test]
    fn cambia_una_cosa_cada_vez_encima_de_lo_que_mejor_va() {
        let cosas = |r: &Receta| {
            usize::from(r.grafico.is_some())
                + usize::from(r.version.is_some())
                + r.componentes.len()
                + r.ajustes.len()
        };
        // Si no mejora, se parte otra vez de lo de antes.
        assert!(
            todo(Sintoma::Negro, Fue::Igual)
                .iter()
                .all(|a| cosas(&a.receta) == 1)
        );
        // Si mejora, se conserva. En ventana y a pantalla entera a la vez no.
        for (i, a) in todo(Sintoma::Negro, Fue::Mejor).iter().enumerate() {
            assert_eq!(cosas(&a.receta), i + 1);
        }
        let p = todo(Sintoma::Parpadea, Fue::Mejor);
        let fin = &p.last().expect("hay").receta.ajustes;
        assert!(fin.contains(&Ajuste::PantallaEntera) && !fin.contains(&Ajuste::EnVentana));
    }

    #[test]
    fn se_cambia_al_motor_grafico_que_no_se_usa() {
        let base = Receta::default();
        let con = |usado| siguiente(Sintoma::Cuadros, &base, &[], usado, None).map(|t| t.1);
        assert_eq!(con(None), Some(Cambio::Pintar(Grafico::Dxvk)));
        // Uno antiguo, de Direct3D 8: Mullion no lo sabe pintar.
        assert_eq!(con(Some("DXVK")), Some(Cambio::Ajustar(Ajuste::SinRetina)));
        let elegido = Receta {
            grafico: Some(Grafico::Dxvk),
            ..Receta::default()
        };
        let toca = siguiente(Sintoma::Cuadros, &elegido, &[], Some("DXVK"), None);
        assert_eq!(toca.map(|t| t.1), Some(Cambio::Pintar(Grafico::Mullion)));
        // OpenTTD pinta con OpenGL: cambiar de motor de Direct3D no le hace nada.
        assert_eq!(
            con(Some("WineMetalGL")),
            Some(Cambio::Ajustar(Ajuste::SinRetina))
        );
    }

    #[test]
    fn otro_sintoma_empieza_su_lista_y_lo_arreglado_no_cuenta() {
        let negro = todo(Sintoma::Negro, Fue::Igual);
        let base = Receta::default();
        assert!(siguiente(Sintoma::Lento, &base, &negro, None, None).is_some());
        let mut arreglado = negro;
        arreglado.last_mut().expect("hay").fue = Fue::Bien;
        assert!(siguiente(Sintoma::Negro, &base, &arreglado, None, None).is_some());
        // Sin versión guardada no se ofrece volver a ella.
        assert!(
            !todo_sin_version(Sintoma::Mando)
                .iter()
                .any(|c| matches!(c, Cambio::Version(_)))
        );
    }

    fn todo_sin_version(s: Sintoma) -> Vec<Cambio> {
        let (base, mut apuntes) = (Receta::default(), Vec::new());
        while let Some(toca) = siguiente(s, &base, &apuntes, None, None) {
            apuntes.push(apunte(s, toca, Fue::Igual));
        }
        apuntes.into_iter().map(|a| a.cambio).collect()
    }
}
