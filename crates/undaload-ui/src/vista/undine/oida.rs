//! Qué se oye de Undine cuando no habla. Se mira lo que hace en cada vuelta y, si acaba de cambiar a algo que tiene
//! sonido, se dice cuál: quien la mueve no tiene que saber nada de esto.
//!
//! Lo que lleva `None` va callado a propósito, y el porqué está a su lado. Los `match` no tienen «lo demás»: una
//! emoción o un rato nuevos no compilan hasta que se decida.

use undaload_voz::{Animo as Tono, Gesto as Oido};

use super::animos::Animo as Siente;
use super::guion::Gesto as EnEncuentro;
use super::*;

/// De dónde sale: lo que hace sola se oye muy de vez en cuando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origen {
    /// Contesta a algo que ha hecho la persona o que ha pasado.
    Responde,
    /// Se entretiene.
    Reposo,
}

/// Lo que se le vio la última vez.
#[derive(Debug, Default)]
pub(crate) struct Oida {
    gesto: Option<Gesto>,
    lleva: f32,
    humor: Option<(Emocion, f32)>,
    rato: Option<(Rato, usize)>,
    toques: usize,
    arrastra: bool,
    encuentro: Option<EnEncuentro>,
    /// Lo que decía el bocadillo.
    dicho: Option<String>,
}

/// Lo que piensa sin que se oiga nada, y lo que trabaja antes de tararear.
const CAVILA: f32 = 4.0;
const TARAREA: f32 = 25.0;
/// Lo que espera una respuesta antes de recordar que sigue ahí.
const ESPERA: f32 = 40.0;

impl Oida {
    /// Lo que acaba de hacer, si se oye.
    pub(crate) fn mirar(&mut self, s: &State) -> Option<(Oido, Origen)> {
        let u = &s.undine;
        let dicho = self.dicho.take();
        let antes = std::mem::replace(self, Self::ahora(s));
        self.dicho = dicho;
        // La primera vez se apunta cómo está, y nada más.
        let gesto = antes.gesto?;
        if self.encuentro != antes.encuentro
            && let Some(ahora) = self.encuentro
        {
            return Some((del_encuentro(ahora, antes.encuentro)?, Origen::Responde));
        }
        let siente = self.humor.filter(|(e, lleva)| {
            antes
                .humor
                .is_none_or(|(otro, llevaba)| otro != *e || *lleva < llevaba)
        });
        if self.toques != antes.toques {
            // Al marearse, enfadarse o despertar se oye eso; si no, que la han tocado.
            let suyo = match siente {
                Some((e @ (Emocion::Mareo | Emocion::Enfado), _)) => de_emocion(e),
                _ if gesto == Gesto::Duerme => Some(Oido::Despierta),
                _ => Some(Oido::Tocada),
            };
            return suyo.map(|o| (o, Origen::Responde));
        }
        if self.arrastra && !antes.arrastra {
            return Some((Oido::Duda, Origen::Responde));
        }
        if u.gesto != gesto {
            let oido = match (gesto, u.gesto) {
                (Gesto::Duerme, _) => Some(Oido::Despierta),
                (_, Gesto::Consigue) => self.humor.and_then(|(e, _)| de_emocion(e)),
                (_, Gesto::NoPuede) if s.hueco.sin_sitio() => Some(Oido::Pena),
                (_, Gesto::NoPuede) => Some(Oido::Verguenza),
                (_, Gesto::Pregunta) => Some(Oido::Duda),
                (_, Gesto::Duerme) => return Some((Oido::Duerme, Origen::Reposo)),
                // Escribir no suena, y pensar o trabajar, solo si va para largo.
                (_, Gesto::Quieta | Gesto::Escucha | Gesto::Piensa | Gesto::Trabaja) => None,
            };
            if oido.is_some() {
                return oido.map(|o| (o, Origen::Responde));
            }
        }
        let pasa = |segundos: f32| antes.lleva < segundos && u.lleva >= segundos;
        match u.gesto {
            Gesto::Piensa if pasa(CAVILA) => return Some((Oido::Piensa, Origen::Responde)),
            Gesto::Trabaja if pasa(TARAREA) => return Some((Oido::Tararea, Origen::Reposo)),
            Gesto::Pregunta if pasa(ESPERA) => return Some((Oido::Espera, Origen::Reposo)),
            _ => {}
        }
        if let Some((e, _)) = siente {
            // Con algo que se le acaba de pedir, contesta; si no, es una ocurrencia suya.
            let pedido = matches!(u.gesto, Gesto::Piensa | Gesto::Trabaja | Gesto::Escucha);
            let origen = if pedido {
                Origen::Responde
            } else {
                Origen::Reposo
            };
            return de_emocion(e).map(|o| (o, origen));
        }
        let (cual, paso) = self.rato.filter(|r| antes.rato != Some(*r))?;
        (paso == cuando_se_oye(cual))
            .then(|| de_rato(cual))
            .flatten()
            .map(|o| (o, Origen::Reposo))
    }

    /// Lo que acaba de salir en su bocadillo. No se mira dos veces en la misma vuelta.
    pub(crate) fn bocadillo(&mut self, s: &State) -> Option<String> {
        let ahora = s.undine.dicho.as_ref().map(|d| &d.texto);
        if ahora == self.dicho.as_ref() {
            return None;
        }
        self.dicho = ahora.cloned();
        self.dicho.clone()
    }

    fn ahora(s: &State) -> Self {
        let u = &s.undine;
        Self {
            gesto: Some(u.gesto),
            lleva: u.lleva,
            humor: u.humor.map(|h| (h.emocion, h.lleva)),
            rato: u.rato.as_ref().map(|r| (r.cual, r.paso)),
            toques: u.toques,
            arrastra: u.arrastre.is_some(),
            encuentro: s.encuentro.haciendo(),
            dicho: None,
        }
    }
}

/// Con qué tono dice lo que contesta, según cómo le sienta. Nada, si el modelo no lo ha dicho.
pub(crate) fn tono(s: &State) -> Option<Tono> {
    if delicada(s) {
        return Some(Tono::Apenada);
    }
    Some(match s.undine.sentido?.animo {
        Siente::Apenada
        | Siente::Preocupada
        | Siente::Avergonzada
        | Siente::Apurada
        | Siente::Nostalgica
        | Siente::ConSueno => Tono::Apenada,
        Siente::Ilusionada | Siente::Animosa | Siente::Risuena => Tono::Entusiasmada,
        Siente::Curiosa | Siente::Sorprendida | Siente::Traviesa | Siente::Pensativa => {
            Tono::Curiosa
        }
        Siente::Contenta | Siente::Orgullosa | Siente::Satisfecha | Siente::Aliviada => {
            Tono::Contenta
        }
        Siente::Tierna
        | Siente::Agradecida
        | Siente::SeDespide
        | Siente::Tranquila
        | Siente::Acompana => Tono::Tranquila,
        // Estos son del rato, no de la conversación.
        Siente::Concentrada
        | Siente::Timida
        | Siente::Impaciente
        | Siente::RecienLevantada
        | Siente::Despejada
        | Siente::MediaTarde
        | Siente::Madrugada
        | Siente::Atenta
        | Siente::Distraida
        | Siente::Esceptica
        | Siente::ConFrio
        | Siente::Acalorada => return None,
    })
}

/// Al ayudar a encontrar webs. El saludo lleva su música.
fn del_encuentro(ahora: EnEncuentro, antes: Option<EnEncuentro>) -> Option<Oido> {
    match ahora {
        EnEncuentro::Asoma => Some(Oido::Duda),
        EnEncuentro::Ofrece => Some(Oido::Espera),
        // Coge aire una vez, al empezar.
        EnEncuentro::Busca => Some(Oido::Esfuerzo),
        // Una por botella cansaría: solo la primera.
        EnEncuentro::Trae(_) => {
            (!matches!(antes, Some(EnEncuentro::Trae(_)))).then_some(Oido::Encuentra)
        }
        EnEncuentro::Acaba => Some(Oido::Orgullo),
        EnEncuentro::Nada => Some(Oido::NoEncuentra),
        EnEncuentro::Vuelve => Some(Oido::Despide),
        // La persona está eligiendo, o lo ha parado ella: no hay nada que decirle.
        EnEncuentro::Saluda | EnEncuentro::Elige | EnEncuentro::Espera => None,
    }
}

fn de_emocion(e: Emocion) -> Option<Oido> {
    Some(match e {
        Emocion::Miedo | Emocion::Brujas => Oido::Miedo,
        Emocion::Risa | Emocion::Infancia | Emocion::Tarta => Oido::Risa,
        Emocion::Lista | Emocion::Ciencia | Emocion::Guardia => Oido::Asiente,
        Emocion::Amor | Emocion::Gracias | Emocion::Animales => Oido::Ternura,
        Emocion::Accion | Emocion::Deporte | Emocion::Obra | Emocion::Barre | Emocion::Maletas => {
            Oido::Esfuerzo
        }
        Emocion::Espacio
        | Emocion::Asombro
        | Emocion::Dragones
        | Emocion::Dinosaurio
        | Emocion::Cine
        | Emocion::Estreno => Oido::Asombro,
        Emocion::Juego
        | Emocion::Heroina
        | Emocion::Pirata
        | Emocion::Animo
        | Emocion::Motor
        | Emocion::Viaje => Oido::Animo,
        Emocion::Magia
        | Emocion::Contenta
        | Emocion::Fiesta
        | Emocion::Navidad
        | Emocion::Anime
        | Emocion::Verano
        | Emocion::Baile
        | Emocion::Sol => Oido::Alegria,
        Emocion::Misterio | Emocion::Curiosa | Emocion::Pergamino | Emocion::Historia => {
            Oido::Busca
        }
        Emocion::Drama | Emocion::Lluvia | Emocion::SinCable => Oido::Pena,
        Emocion::Rubor | Emocion::Complice => Oido::Verguenza,
        Emocion::Orgullo | Emocion::Realeza | Emocion::Cocina => Oido::Orgullo,
        Emocion::Mareo => Oido::Mareo,
        Emocion::Frio => Oido::Frio,
        Emocion::Saludo => Oido::Saluda,
        Emocion::Sorpresa | Emocion::Golpe | Emocion::Doble | Emocion::Atenta => Oido::Sorpresa,
        Emocion::Atrapa => Oido::Encuentra,
        Emocion::Escapa => Oido::NoEncuentra,
        Emocion::Enfado => Oido::Enfado,
        Emocion::Aburrida | Emocion::Trasnocha => Oido::Bosteza,
        Emocion::Robot | Emocion::Estudio | Emocion::Espera => Oido::Piensa,
        Emocion::Arte | Emocion::Mar | Emocion::Naturaleza => Oido::Tararea,
        // Con música de por medio no canta encima.
        Emocion::Musica | Emocion::Rock | Emocion::Orquesta | Emocion::Canto | Emocion::Oidos => {
            return None;
        }
        // Leer, meditar, un poema o la noche piden silencio.
        Emocion::Lectura | Emocion::Calma | Emocion::Poesia | Emocion::Noche => return None,
        // Lo que hace es estarse muy quieta.
        Emocion::Oeste => return None,
    })
}

fn de_rato(r: Rato) -> Option<Oido> {
    Some(match r {
        Rato::Bosteza => Oido::Bosteza,
        Rato::Pesca => Oido::Encuentra,
        Rato::CuentaEstrellas | Rato::Despega | Rato::Mariposa => Oido::Asombro,
        Rato::Malabares => Oido::Verguenza,
        Rato::Cucu => Oido::Saluda,
        Rato::Estornuda => Oido::Estornudo,
        Rato::Tararea | Rato::Pinta | Rato::SePeina | Rato::Cocina => Oido::Tararea,
        Rato::Merienda => Oido::Orgullo,
        Rato::Visita | Rato::Corazon => Oido::Ternura,
        Rato::Baila | Rato::Conjura => Oido::Alegria,
        Rato::Lee => Oido::Sorpresa,
        Rato::Dinosaurio | Rato::Robotea => Oido::Risa,
        Rato::Curiosea | Rato::Investiga | Rato::Explora => Oido::Busca,
        Rato::Aborda => Oido::Animo,
        Rato::Chaparron => Oido::Frio,
        Rato::Entrena => Oido::Esfuerzo,
        Rato::Vigila => Oido::Espera,
        // Soplar, flotar, beber, repasar y meditar no hacen ruido.
        Rato::Pompas | Rato::Barquito | Rato::Flota | Rato::Taza | Rato::Repasa | Rato::Medita => {
            return None;
        }
        // Solo pasan con música puesta, y entonces se calla.
        Rato::Dirige | Rato::Guitarrea | Rato::Canturrea => return None,
    })
}

/// En qué paso del rato se oye: cuando salpica o gira, si no cuando dice algo, y si no al empezar.
fn cuando_se_oye(r: Rato) -> usize {
    let pasos = r.pasos();
    let mueve = pasos
        .iter()
        .position(|p| matches!(p.hace, Hace::Salpica | Hace::Gira));
    mueve
        .or_else(|| pasos.iter().position(|p| !p.dice.is_empty()))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_oye_en_un_paso_que_existe() {
        for r in Rato::TODOS {
            assert!(cuando_se_oye(r) < r.pasos().len(), "{r:?}");
        }
        let estornudo = Rato::Estornuda.pasos();
        assert_eq!(
            estornudo[cuando_se_oye(Rato::Estornuda)].hace,
            Hace::Salpica,
            "al estornudar, no antes"
        );
    }

    #[test]
    fn se_oye_lo_que_cambia_y_una_sola_vez() {
        let mut s = State::default();
        let mut oida = Oida::default();
        assert_eq!(oida.mirar(&s), None, "al empezar a mirarla no se oye nada");
        s.undine.tocar();
        assert_eq!(oida.mirar(&s), Some((Oido::Tocada, Origen::Responde)));
        assert_eq!(oida.mirar(&s), None);
        for _ in 0..12 {
            s.undine.tocar();
        }
        assert!(matches!(
            oida.mirar(&s),
            Some((Oido::Mareo | Oido::Enfado | Oido::Tocada, Origen::Responde))
        ));
    }

    #[test]
    fn lo_que_hace_sola_es_de_reposo() {
        let mut s = State::default();
        let mut oida = Oida::default();
        oida.mirar(&s);
        s.undine
            .empezar_paso(Rato::Tararea, cuando_se_oye(Rato::Tararea));
        assert_eq!(oida.mirar(&s), Some((Oido::Tararea, Origen::Reposo)));
        s.undine.sentir(Emocion::Musica, 3.0);
        assert_eq!(oida.mirar(&s), None, "con música, callada");
    }

    /// Lo que siente cambia el tono, y lo delicado, más que nada.
    #[test]
    fn dice_las_cosas_con_el_tono_de_como_le_sientan() {
        let mut s = State::default();
        assert_eq!(tono(&s), None);
        assert!(siente(&mut s, "ilusión", "mucho", false));
        assert_eq!(tono(&s), Some(Tono::Entusiasmada));
        assert!(siente(&mut s, "ternura", "normal", true));
        assert_eq!(tono(&s), Some(Tono::Apenada));
    }

    /// Entre que suena una sílaba y se ve su boca, y su letra, menos de 80 ms. Con el sonido de verdad y el volumen a cero.
    #[test]
    #[ignore = "usa la salida de sonido del Mac"]
    fn la_boca_y_la_letra_van_con_la_voz() {
        use std::time::{Duration, Instant};
        const FOTOGRAMA: f64 = 1.0 / 60.0;
        let texto = "He encontrado siete películas, y la mejor es la primera.";
        let mut s = State {
            pantalla: Pantalla::Asistente,
            ..State::default()
        };
        s.undine.otra_vista(true);
        s.undine.sitio.set(Some([400.0, 300.0]));
        s.undine.a_la_vista = true;
        texto_al_dia(&mut s, 0.0, true, false);
        s.mensajes
            .push(crate::state::Mensaje::nuevo(Rol::Usuario, "hola"));
        crate::sonidos::decir_sin_que_se_oiga(&mut s, 0.0);
        std::thread::sleep(Duration::from_millis(600));
        s.mensajes
            .push(crate::state::Mensaje::nuevo(Rol::Asistente, texto));
        let desde = Instant::now();
        // Por sílaba: cuándo se oye, y cuándo se ven su boca y su última letra, en segundos.
        let mut silabas: Vec<(f64, usize, char, Option<f64>, Option<f64>)> = Vec::new();
        while desde.elapsed() < Duration::from_secs(4) {
            let t = desde.elapsed().as_secs_f64();
            texto_al_dia(&mut s, t, true, false);
            crate::sonidos::decir_sin_que_se_oiga(&mut s, t);
            if let Some(d) = crate::sonidos::diciendo(&s)
                && silabas.is_empty()
            {
                let empieza = desde.elapsed().as_secs_f64() - f64::from(d.segundos);
                silabas.extend(d.guion.iter().map(|g| {
                    let suena = empieza + f64::from(g.cuando);
                    (suena, d.desde + g.hasta, g.vocal, None, None)
                }));
            }
            // Lo calculado ahora se ve al acabar el fotograma.
            let se_ve = t + FOTOGRAMA;
            if let Some(h) = &s.undine.habla {
                let (boca, leido) = (h.cara().boca, h.leido());
                for (i, (suena, hasta, vocal, vista, letra)) in silabas.iter_mut().enumerate() {
                    let meta = super::super::habla::Boca::de_letra(*vocal);
                    let cerca = (boca.abre - meta.abre).abs() < 0.25
                        && (boca.redonda - meta.redonda).abs() < 0.4;
                    if vista.is_none() && cerca && se_ve > *suena {
                        *vista = Some(se_ve - *suena);
                    }
                    if letra.is_none() && leido >= *hasta && (i > 0 || se_ve > *suena) {
                        *letra = Some(se_ve - *suena);
                    }
                }
            }
            std::thread::sleep(Duration::from_secs_f64(FOTOGRAMA));
        }
        assert!(silabas.len() > 8, "no ha sonado: {}", silabas.len());
        let peor = |de: fn(&(f64, usize, char, Option<f64>, Option<f64>)) -> Option<f64>| {
            let ms = silabas
                .iter()
                .map(|s| de(s).map_or(f64::INFINITY, f64::abs) * 1000.0);
            ms.fold(0.0, f64::max)
        };
        for (suena, hasta, vocal, vista, letra) in &silabas {
            println!("{suena:.3} {hasta} {vocal} boca {vista:?} letra {letra:?}");
        }
        let (boca, letra) = (peor(|s| s.3), peor(|s| s.4));
        println!("lo peor: boca {boca:.0} ms, letra {letra:.0} ms");
        assert!(boca < 80.0 && letra < 80.0);
    }
}
