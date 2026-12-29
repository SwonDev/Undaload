//! Qué se pulsa y qué no. No sabe de ventanas: recibe botones y contesta.

use std::collections::HashMap;

/// Lo que hace un botón que se reconoce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Funcion {
    /// Pasar a la siguiente pantalla.
    Continuar,
    /// Empezar a instalar. La persona ya dijo que sí a este paquete.
    Instalar,
    /// Cerrar al terminar.
    Cerrar,
    /// Dejar el paquete donde está: la copia es de la app, que la borra ella.
    Conservar,
    /// Aceptar una licencia. Se reconoce para no pulsarlo.
    Licencia,
}

/// Por qué le toca a la persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motivo {
    /// macOS pide la contraseña o el Touch ID.
    Clave,
    /// Hay que leer y aceptar una licencia.
    Licencia,
    /// Algo que no se reconoce, o en lo que hay que elegir.
    Desconocido,
    /// macOS no deja, o ha dejado de dejar, manejar esa app.
    SinPermiso,
    /// Lleva demasiado.
    Tarda,
}

/// Qué clase de control es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Papel {
    /// Un botón.
    Boton,
    /// Un campo de contraseña.
    Secreto,
}

/// Un control de la ventana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    /// Lo que pone. Lo ha escrito otro: solo se compara, no sale de aquí.
    pub rotulo: String,
    /// Qué es.
    pub papel: Papel,
    /// Se puede pulsar.
    pub activo: bool,
}

/// Lo que hay en la ventana en un momento.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vista {
    /// Botones y campos de contraseña.
    pub controles: Vec<Control>,
    /// macOS está pidiendo la clave en otra ventana.
    pub pide_clave: bool,
    /// macOS no deja ver la ventana.
    pub sin_permiso: bool,
}

/// Qué rótulo hace qué. Compara el texto entero: «Continuar y comprar» no es «Continuar».
#[derive(Clone, Debug, Default)]
pub struct Vocabulario(HashMap<String, Funcion>);

impl Vocabulario {
    /// Lo que pone el Instalador en español y en inglés, por si no se pudieran leer sus textos.
    pub fn de_serie() -> Self {
        let mut v = Self::default();
        for (rotulo, funcion) in [
            ("Continuar", Funcion::Continuar),
            ("Continue", Funcion::Continuar),
            ("Instalar", Funcion::Instalar),
            ("Install", Funcion::Instalar),
            ("Cerrar", Funcion::Cerrar),
            ("Close", Funcion::Cerrar),
            ("Conservar", Funcion::Conservar),
            ("Keep", Funcion::Conservar),
            ("Acepto", Funcion::Licencia),
            ("Agree", Funcion::Licencia),
        ] {
            v.anadir(rotulo, funcion);
        }
        v
    }

    /// Añade un rótulo. Si en otro idioma ya quería decir otra cosa, no se pulsa: se queda en licencia,
    /// que espera a la persona.
    pub fn anadir(&mut self, rotulo: &str, funcion: Funcion) {
        let rotulo = rotulo.trim();
        if rotulo.is_empty() {
            return;
        }
        self.0
            .entry(rotulo.to_owned())
            .and_modify(|ya| {
                if *ya != funcion {
                    *ya = Funcion::Licencia;
                }
            })
            .or_insert(funcion);
    }

    fn leer(&self, rotulo: &str) -> Option<Funcion> {
        self.0.get(rotulo.trim()).copied()
    }

    /// Cuántos conoce.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// No conoce ninguno.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Qué hacer con lo que se ve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Pulsar este control.
    Pulsar(usize, Funcion),
    /// No hay nada que hacer todavía.
    Esperar,
    /// Le toca a la persona.
    TeToca(Motivo),
    /// No se reconoce nada que pulsar.
    NoSe,
}

/// Pulsaciones que admite una instalación: ninguna de verdad pasa de diez.
const MAX_PULSADOS: usize = 25;
/// Veces que se repite un botón que no cambia nada.
const MAX_REPETIDOS: usize = 3;

/// Lleva la cuenta de por dónde va.
#[derive(Debug)]
pub struct Guia {
    vocabulario: Vocabulario,
    instalado: bool,
    cerrado: bool,
    pulsados: usize,
    ultimo: Option<(Funcion, Vista)>,
    repetidos: usize,
}

impl Guia {
    /// Una que empieza.
    pub fn nueva(vocabulario: Vocabulario) -> Self {
        Self {
            vocabulario,
            instalado: false,
            cerrado: false,
            pulsados: 0,
            ultimo: None,
            repetidos: 0,
        }
    }

    /// Se pulsó Instalar y después Cerrar.
    pub fn ha_acabado(&self) -> bool {
        self.instalado && self.cerrado
    }

    /// Qué toca con lo que se ve.
    pub fn decidir(&self, vista: &Vista) -> Paso {
        if vista.pide_clave || vista.controles.iter().any(|c| c.papel == Papel::Secreto) {
            return Paso::TeToca(Motivo::Clave);
        }
        // Después de la clave: lo que hay delante puede ser macOS preguntando si deja.
        if vista.sin_permiso {
            return Paso::TeToca(Motivo::SinPermiso);
        }
        let mut hay: HashMap<Funcion, Vec<usize>> = HashMap::new();
        for (i, c) in vista.controles.iter().enumerate() {
            if let Some(funcion) = self.vocabulario.leer(&c.rotulo) {
                hay.entry(funcion).or_default().push(i);
            }
        }
        if hay.contains_key(&Funcion::Licencia) {
            return Paso::TeToca(Motivo::Licencia);
        }
        // Antes de instalar no se cierra nada, y después no se vuelve a instalar.
        let orden: &[Funcion] = if self.instalado {
            &[Funcion::Conservar, Funcion::Cerrar]
        } else {
            &[Funcion::Instalar, Funcion::Continuar]
        };
        for funcion in orden {
            let Some(cuales) = hay.get(funcion) else {
                continue;
            };
            // Dos iguales: uno de ellos no es del Instalador, y no se adivina cuál.
            let [i] = cuales[..] else {
                return Paso::NoSe;
            };
            if !vista.controles[i].activo {
                // Instalando, los botones están apagados. Antes de instalar es que falta elegir algo.
                return if self.instalado {
                    Paso::Esperar
                } else {
                    Paso::NoSe
                };
            }
            let atascado = self.repetidos >= MAX_REPETIDOS
                && self.ultimo.as_ref().is_some_and(|(_, v)| v == vista);
            if self.pulsados >= MAX_PULSADOS || atascado {
                return Paso::NoSe;
            }
            return Paso::Pulsar(i, *funcion);
        }
        // Mientras instala, los botones están apagados. Uno encendido que no se conoce, como
        // «Reiniciar», es para la persona.
        let algo_que_decidir = vista
            .controles
            .iter()
            .any(|c| c.activo && self.vocabulario.leer(&c.rotulo).is_none());
        if self.instalado && !algo_que_decidir {
            Paso::Esperar
        } else {
            Paso::NoSe
        }
    }

    /// Ya se pulsó Instalar: lo que falta puede tardar lo que haga falta.
    pub fn instalando(&self) -> bool {
        self.instalado
    }

    /// Se ha pulsado `funcion` con esta vista delante.
    pub fn pulsado(&mut self, funcion: Funcion, vista: &Vista) {
        let igual = self
            .ultimo
            .as_ref()
            .is_some_and(|(f, v)| *f == funcion && v == vista);
        self.repetidos = if igual { self.repetidos + 1 } else { 1 };
        self.pulsados += 1;
        self.instalado |= funcion == Funcion::Instalar;
        self.cerrado |= funcion == Funcion::Cerrar;
        self.ultimo = Some((funcion, vista.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vista(rotulos: &[&str]) -> Vista {
        Vista {
            controles: rotulos
                .iter()
                .map(|r| Control {
                    rotulo: (*r).into(),
                    papel: Papel::Boton,
                    activo: true,
                })
                .collect(),
            ..Vista::default()
        }
    }

    fn guia() -> Guia {
        Guia::nueva(Vocabulario::de_serie())
    }

    #[test]
    fn solo_pulsa_rotulos_enteros_y_conocidos() {
        let g = guia();
        assert_eq!(
            g.decidir(&vista(&["Retroceder", "Continuar"])),
            Paso::Pulsar(1, Funcion::Continuar)
        );
        for ajeno in [
            "Continuar y pagar",
            "continuar",
            "Continuar\u{200b}",
            "Conti\u{202e}nuar",
            "Pulsa Continuar",
            "Permitir",
            "OK",
            "Aceptar",
            "Trasladar a la papelera",
            "Reiniciar",
            "",
        ] {
            assert_eq!(g.decidir(&vista(&[ajeno])), Paso::NoSe, "{ajeno:?}");
        }
    }

    #[test]
    fn la_clave_y_la_licencia_son_de_la_persona_aunque_haya_algo_que_pulsar() {
        let g = guia();
        let licencia = vista(&["Continuar", "Acepto", "No acepto"]);
        assert_eq!(g.decidir(&licencia), Paso::TeToca(Motivo::Licencia));
        let mut clave = vista(&["Instalar"]);
        clave.pide_clave = true;
        assert_eq!(g.decidir(&clave), Paso::TeToca(Motivo::Clave));
        clave.sin_permiso = true;
        assert_eq!(
            g.decidir(&clave),
            Paso::TeToca(Motivo::Clave),
            "macOS está preguntando"
        );
        let mut clave = vista(&["Continuar", "x"]);
        clave.controles[1].papel = Papel::Secreto;
        assert_eq!(g.decidir(&clave), Paso::TeToca(Motivo::Clave));
    }

    #[test]
    fn sin_permiso_lo_dice_y_no_parece_que_no_haya_nada() {
        let mut nada = Vista::default();
        assert_eq!(guia().decidir(&nada), Paso::NoSe);
        nada.sin_permiso = true;
        assert_eq!(guia().decidir(&nada), Paso::TeToca(Motivo::SinPermiso));
    }

    #[test]
    fn no_cierra_antes_ni_instala_dos_veces() {
        let mut g = guia();
        assert_eq!(g.decidir(&vista(&["Cerrar"])), Paso::NoSe);
        assert_eq!(g.decidir(&vista(&["Conservar"])), Paso::NoSe);
        let v = vista(&["Instalar", "Continuar"]);
        assert_eq!(g.decidir(&v), Paso::Pulsar(0, Funcion::Instalar));
        g.pulsado(Funcion::Instalar, &v);
        assert_eq!(g.decidir(&v), Paso::Esperar);
        assert_eq!(g.decidir(&vista(&["Reiniciar"])), Paso::NoSe);
        let mut apagado = vista(&["Personalizar"]);
        apagado.controles[0].activo = false;
        assert_eq!(g.decidir(&apagado), Paso::Esperar, "está instalando");
        assert_eq!(
            g.decidir(&vista(&["Cerrar"])),
            Paso::Pulsar(0, Funcion::Cerrar)
        );
    }

    #[test]
    fn dos_botones_iguales_o_uno_apagado_no_se_adivinan() {
        let g = guia();
        assert_eq!(g.decidir(&vista(&["Continuar", "Continuar"])), Paso::NoSe);
        let mut v = vista(&["Continuar"]);
        v.controles[0].activo = false;
        assert_eq!(g.decidir(&v), Paso::NoSe, "falta elegir algo");
    }

    #[test]
    fn un_rotulo_con_dos_sentidos_espera_a_la_persona() {
        let mut v = Vocabulario::de_serie();
        v.anadir("Oke", Funcion::Continuar);
        v.anadir("Oke", Funcion::Instalar);
        v.anadir("  ", Funcion::Continuar);
        let g = Guia::nueva(v);
        assert_eq!(g.decidir(&vista(&["Oke"])), Paso::TeToca(Motivo::Licencia));
    }
}
