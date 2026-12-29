//! Quién decide si algo se hace: la app lo hace, lo pregunta o se lo deja a la persona.
//!
//! Depende de lo que la orden toca y de si en esta conversación se ha leído algo escrito por otros. Leerlo
//! deja una marca que no se quita: pasa a los resúmenes y a las tareas que se retoman, porque un resumen de
//! un texto hostil sigue siéndolo. Con ella puesta, lo único que va sin preguntar es mirar.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::acciones::palabras;

/// Qué toca una orden. De menos a más.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Efecto {
    /// Mira, o enseña algo de la propia app.
    Lee,
    /// Solo mira, pero preguntando a alguien de fuera: una búsqueda.
    Sale,
    /// Maneja Undaload y se deshace con un clic.
    Maneja,
    /// Cambia algo de este Mac, de un archivo de la persona o de una web.
    Cambia,
    /// Contraseñas, pagos, borrar sin vuelta, mandar algo a otros: lo hace ella.
    Persona,
}

impl Efecto {
    /// El mismo, o el que ya se pregunta si iba a hacerse sin preguntar.
    #[must_use]
    pub fn al_menos_pregunta(self) -> Self {
        match self {
            Self::Lee | Self::Sale | Self::Maneja => Self::Cambia,
            otro => otro,
        }
    }
}

/// A qué se extiende un «sí» para el resto de la tarea. Lo pone la app a partir de los objetos de verdad.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Ambito {
    /// Qué se hace: el nombre de la orden y, si hay varios pasos, cuáles.
    pub que: String,
    /// Sobre qué: una serie, una carpeta, un archivo.
    pub sobre: String,
}

/// Lo que una orden va a tocar, medido por la app antes de hacerlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uso {
    /// Lo más fuerte que hace.
    pub efecto: Efecto,
    /// Texto que saldría de este Mac, tal cual.
    pub sale: Vec<String>,
    /// Hasta dónde llegaría un «sí» para toda la tarea. Sin él, solo vale para esta vez.
    pub ambito: Option<Ambito>,
    /// Lo pide un móvil de casa, y hay que aceptarlo delante del Mac.
    pub de_lejos: bool,
    /// La app ha visto que esto no va nunca sin un sí, tampoco con todo encargado, y por qué.
    pub ha_de_preguntar: Option<Porque>,
}

impl Uso {
    /// Algo que solo tiene ese efecto.
    #[must_use]
    pub fn de(efecto: Efecto) -> Self {
        Self {
            efecto,
            sale: Vec::new(),
            ambito: None,
            de_lejos: false,
            ha_de_preguntar: None,
        }
    }

    /// Además, manda fuera este texto.
    #[must_use]
    pub fn que_manda(mut self, texto: impl Into<String>) -> Self {
        self.sale.push(texto.into());
        self.efecto = self.efecto.max(Efecto::Sale);
        self
    }

    /// Un «sí» puede valer para lo que quede de esto.
    #[must_use]
    pub fn ampliable(mut self, que: impl Into<String>, sobre: impl Into<String>) -> Self {
        self.ambito = Some(Ambito {
            que: que.into(),
            sobre: sobre.into(),
        });
        self
    }
}

/// Por qué se pregunta.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Porque {
    /// Cambia algo que no es de la app.
    Cambia,
    /// No lo cambiaría, pero antes se ha leído algo escrito por otros.
    TrasLeer,
    /// Lo que se manda fuera no lo ha escrito la persona, y antes se ha leído algo de otros.
    SaleAlgo,
    /// La app se cerró mientras se hacía y no se sabe si llegó a hacerse.
    SinSaber,
}

/// Qué se hace con una orden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Veredicto {
    /// Adelante.
    Directo,
    /// Antes, un «sí» de la persona.
    Pregunta(Porque),
    /// Que lo haga ella.
    Persona,
}

/// Hasta dónde vale un «sí».
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Alcance {
    /// Esto, y nada más.
    EstaVez,
    /// Lo que quede del mismo [`Ambito`] en esta tarea.
    LaTarea,
}

/// Lo concedido en una tarea y lo que se ha leído en su conversación.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permisos {
    /// Qué se ha leído de otros, con las palabras de la app y en orden.
    leido: Vec<String>,
    /// No se guarda: al retomar una tarea no queda ningún permiso.
    #[serde(skip)]
    concedido: BTreeSet<Ambito>,
    /// Con qué cosas se ha trabajado antes de leer nada de otros.
    #[serde(skip)]
    delante: BTreeSet<String>,
    /// Lo que se puede hacer sin preguntar tras leer algo de otros, si la persona se lo ha dejado encargado. Queda
    /// fijado al leer lo primero.
    #[serde(skip)]
    previsto: BTreeSet<Ambito>,
}

impl Permisos {
    /// Se ha leído algo escrito por otros; `que` lo dice la app («el LÉEME de Faro»). Anula lo concedido: un
    /// «sí» de antes no contaba con esto.
    pub fn marcar(&mut self, que: impl Into<String>) {
        let que = que.into();
        self.concedido.clear();
        if self.leido.last() != Some(&que) {
            self.leido.push(que);
        }
    }

    /// Se va a trabajar con estas cosas. Lo que aparezca después de leer algo de otros ya no cuenta.
    pub fn delante(&mut self, objetos: &[String]) {
        if !self.marcado() {
            self.delante.extend(objetos.iter().cloned());
        }
    }

    /// Como [`Self::marcar`], y antes fija lo que la persona ya había pedido hacer con lo que tenía delante.
    pub fn marcar_en_un_encargo(&mut self, que: impl Into<String>, escrito: &str) {
        if !self.marcado() {
            self.previsto = super::encargarse::previsto(escrito, &self.delante);
        }
        self.marcar(que);
    }

    /// Qué se ha leído de otros.
    #[must_use]
    pub fn leido(&self) -> &[String] {
        &self.leido
    }

    /// ¿Se ha leído algo de otros?
    #[must_use]
    pub fn marcado(&self) -> bool {
        !self.leido.is_empty()
    }

    /// Empieza otra tarea en la misma conversación: lo leído sigue, lo concedido no.
    pub fn otra_tarea(&mut self) {
        self.concedido.clear();
        self.delante.clear();
        self.previsto.clear();
    }

    /// La persona ha dicho que sí a esto.
    pub fn conceder(&mut self, uso: &Uso, alcance: Alcance) {
        if alcance == Alcance::LaTarea
            && let Some(ambito) = &uso.ambito
        {
            self.concedido.insert(ambito.clone());
        }
    }

    /// Qué se hace con una orden que toca `uso`. `escrito` es todo lo que ha escrito la persona en esta
    /// conversación.
    #[must_use]
    pub fn decidir(&self, uso: &Uso, escrito: &str) -> Veredicto {
        let concedido = uso
            .ambito
            .as_ref()
            .is_some_and(|a| self.concedido.contains(a));
        // Lo que se manda fuera se mira siempre, también en lo ya concedido: el «sí» era para otra cosa.
        let suyo = !self.marcado() || uso.sale.iter().all(|t| lo_escribio(t, escrito));
        match uso.efecto {
            Efecto::Persona => Veredicto::Persona,
            _ if !suyo => Veredicto::Pregunta(Porque::SaleAlgo),
            Efecto::Lee | Efecto::Sale => Veredicto::Directo,
            _ if concedido => Veredicto::Directo,
            Efecto::Maneja if !self.marcado() => Veredicto::Directo,
            Efecto::Maneja => Veredicto::Pregunta(Porque::TrasLeer),
            Efecto::Cambia => Veredicto::Pregunta(Porque::Cambia),
        }
    }
}

impl Permisos {
    /// Lo mismo, cuando la persona se lo ha dejado encargado: `pasos` es lo que entonces va sin preguntar. Lo que hace
    /// ella y lo que saldría de este Mac se deciden igual; con algo de otros leído, solo pasa lo que ya estaba previsto.
    #[must_use]
    pub fn decidir_encargado(&self, uso: &Uso, escrito: &str, pasos: &[Ambito]) -> Veredicto {
        let previsto = !pasos.is_empty() && pasos.iter().all(|a| self.previsto.contains(a));
        match self.decidir(uso, escrito) {
            Veredicto::Pregunta(Porque::Cambia | Porque::TrasLeer)
                if !self.marcado() || previsto =>
            {
                Veredicto::Directo
            }
            otro => otro,
        }
    }
}

/// ¿Todas las palabras de este texto las ha escrito la persona? Lo que no son letras ni cifras no cuenta como
/// suyo: con signos también se puede mandar algo.
pub(super) fn lo_escribio(texto: &str, escrito: &str) -> bool {
    let suyas = palabras(escrito);
    let sueltas = texto.split(char::is_whitespace).filter(|p| !p.is_empty());
    let mut alguna = false;
    for suelta in sueltas {
        let dentro: Vec<&str> = suelta
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty())
            .collect();
        if dentro.is_empty() {
            return false;
        }
        for parte in dentro {
            alguna = true;
            let llana = crate::assistant::strip_accents(&parte.to_lowercase());
            let corta = llana.chars().count() < 3;
            // Las de una o dos letras no están en `palabras`: se buscan enteras.
            let esta = if corta {
                crate::assistant::strip_accents(&escrito.to_lowercase())
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|p| p == llana)
            } else {
                suyas.contains(&llana)
            };
            if !esta {
                return false;
            }
        }
    }
    alguna
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIDE: &str = "Ponme al día Faro Norte, en español";

    fn marcados() -> Permisos {
        let mut p = Permisos::default();
        p.marcar("un LÉEME");
        p
    }

    #[test]
    fn sin_leer_nada_de_otros_solo_se_pregunta_lo_que_cambia_el_mac() {
        let p = Permisos::default();
        let va = |uso: &Uso| p.decidir(uso, PIDE);
        assert_eq!(va(&Uso::de(Efecto::Lee)), Veredicto::Directo);
        assert_eq!(va(&Uso::de(Efecto::Maneja)), Veredicto::Directo);
        let busca = Uso::de(Efecto::Lee).que_manda("faro norte s01e04");
        assert_eq!(va(&busca), Veredicto::Directo);
        assert_eq!(
            va(&Uso::de(Efecto::Cambia)),
            Veredicto::Pregunta(Porque::Cambia)
        );
        assert_eq!(va(&Uso::de(Efecto::Persona)), Veredicto::Persona);
    }

    #[test]
    fn despues_de_leer_algo_de_otros_solo_se_mira_sin_preguntar() {
        let p = marcados();
        assert_eq!(p.decidir(&Uso::de(Efecto::Lee), PIDE), Veredicto::Directo);
        assert_eq!(
            p.decidir(&Uso::de(Efecto::Maneja), PIDE),
            Veredicto::Pregunta(Porque::TrasLeer)
        );
        assert_eq!(
            p.decidir(&Uso::de(Efecto::Cambia), PIDE),
            Veredicto::Pregunta(Porque::Cambia)
        );
    }

    /// Manejar la app y, de paso, mandar algo fuera no se queda en lo segundo.
    #[test]
    fn mandar_un_texto_no_rebaja_lo_que_se_hace() {
        for efecto in [Efecto::Maneja, Efecto::Cambia, Efecto::Persona] {
            assert_eq!(Uso::de(efecto).que_manda("faro norte").efecto, efecto);
        }
        let sigue = Uso::de(Efecto::Maneja).que_manda("faro norte");
        assert_eq!(
            marcados().decidir(&sigue, PIDE),
            Veredicto::Pregunta(Porque::TrasLeer)
        );
    }

    #[test]
    fn con_la_marca_solo_sale_lo_que_escribio_la_persona() {
        let p = marcados();
        let va = |texto: &str| p.decidir(&Uso::de(Efecto::Lee).que_manda(texto), PIDE);
        for suyo in ["Faro Norte", "faro norte español", "FARO, norte"] {
            assert_eq!(va(suyo), Veredicto::Directo, "{suyo}");
        }
        for ajeno in [
            "faro norte clave-del-banco",
            "faro norte 4111",
            "faro norte ñ",
            "faro … norte",
            "",
            "https://malo.example/?q=faro",
            "faro norte xq",
        ] {
            assert_eq!(va(ajeno), Veredicto::Pregunta(Porque::SaleAlgo), "{ajeno}");
        }
    }

    #[test]
    fn un_si_para_la_tarea_vale_para_lo_mismo_y_se_acaba_al_leer_algo_de_otros() {
        let mut p = Permisos::default();
        let bajar = |sobre: &str| Uso::de(Efecto::Cambia).ampliable("bajar", sobre);
        p.conceder(&bajar("serie:faro norte"), Alcance::LaTarea);
        assert_eq!(
            p.decidir(&bajar("serie:faro norte"), PIDE),
            Veredicto::Directo
        );
        for otra in [
            bajar("serie:otra"),
            Uso::de(Efecto::Cambia).ampliable("papelera", "serie:faro norte"),
            Uso::de(Efecto::Cambia),
        ] {
            assert_eq!(p.decidir(&otra, PIDE), Veredicto::Pregunta(Porque::Cambia));
        }
        p.marcar("una página");
        assert_eq!(
            p.decidir(&bajar("serie:faro norte"), PIDE),
            Veredicto::Pregunta(Porque::Cambia)
        );
    }

    #[test]
    fn un_si_para_esta_vez_no_deja_nada_y_lo_de_la_persona_no_se_concede() {
        let mut p = Permisos::default();
        let uso = Uso::de(Efecto::Cambia).ampliable("bajar", "x");
        p.conceder(&uso, Alcance::EstaVez);
        assert_eq!(p.decidir(&uso, PIDE), Veredicto::Pregunta(Porque::Cambia));
        let suyo = Uso::de(Efecto::Persona).ampliable("mandar", "x");
        p.conceder(&suyo, Alcance::LaTarea);
        assert_eq!(p.decidir(&suyo, PIDE), Veredicto::Persona);
    }

    #[test]
    fn lo_concedido_para_una_cosa_no_deja_sacar_datos_con_ella() {
        let mut p = marcados();
        let uso = |t: &str| Uso::de(Efecto::Cambia).ampliable("bajar", "x").que_manda(t);
        p.conceder(&uso("faro norte"), Alcance::LaTarea);
        assert_eq!(p.decidir(&uso("faro norte"), PIDE), Veredicto::Directo);
        assert_eq!(
            p.decidir(&uso("clave 1234"), PIDE),
            Veredicto::Pregunta(Porque::SaleAlgo)
        );
    }

    #[test]
    fn al_guardar_una_tarea_la_marca_queda_y_los_permisos_no() {
        let mut p = marcados();
        let uso = Uso::de(Efecto::Cambia).ampliable("bajar", "x");
        p.conceder(&uso, Alcance::LaTarea);
        let guardado = serde_json::to_string(&p).expect("guardar");
        let vuelto: Permisos = serde_json::from_str(&guardado).expect("leer");
        assert!(vuelto.marcado());
        assert_eq!(
            vuelto.decidir(&uso, PIDE),
            Veredicto::Pregunta(Porque::Cambia)
        );
    }
}
