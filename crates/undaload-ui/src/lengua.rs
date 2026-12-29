//! Lo que macOS sabe hacer con las palabras en este Mac: pasar a texto lo que se dice y traducir. Aquí, si se puede y
//! en qué idiomas; lo demás, en `reproduccion/oido.rs` y en el lector.

use undaload_brain::AssistantConfig;
use undaload_brain::client::ChatError;
use undaload_engines::lengua::{Idiomas, Lengua, NoTraduce};

use crate::reproduccion::idioma_en_frase;
use crate::runtime::Evento;
use crate::state::State;

/// Lo que hay en este Mac.
#[derive(Debug, Default)]
pub struct DelMac {
    /// Los que tiene puestos la persona. Nada hasta que macOS conteste.
    pub idiomas: Option<Idiomas>,
    pedidos: bool,
    /// Las escenas y las pruebas lo enseñan sin el programa.
    de_muestra: bool,
}

impl DelMac {
    /// Como si estuviera, con esos idiomas.
    pub(crate) fn de_muestra(idiomas: Idiomas) -> Self {
        Self {
            idiomas: Some(idiomas),
            pedidos: true,
            de_muestra: true,
        }
    }
}

/// El programa que lo hace, si este macOS puede con él.
pub(crate) fn programa(s: &State) -> Option<Lengua> {
    (!s.entorno.mudo).then(Lengua::de_la_app).flatten()
}

/// El modelo de la persona, para lo que hace la app por su cuenta.
pub(crate) struct ModeloAMano {
    propio: std::sync::Arc<crate::modelo::Propio>,
    config: AssistantConfig,
    /// Está en sus Mac. A uno de Internet no se le manda nada que nadie haya pedido.
    de_casa: bool,
}

impl ModeloAMano {
    pub(crate) fn de(s: &State) -> Option<Self> {
        let config = crate::conversaciones::para_preguntar(s);
        let de_casa = !config.motor_elegido
            || config
                .direccion_elegida
                .as_deref()
                .is_some_and(crate::calidad::es_de_casa);
        let propio = s.entorno.modelo_propio()?;
        Some(Self {
            propio,
            config,
            de_casa,
        })
    }

    /// Con qué se le pregunta, si es de casa, ya está cargado y no atiende a nadie: ni se despierta ni se le quita a la persona.
    pub(crate) async fn libre(&self) -> Option<AssistantConfig> {
        let config = &self.config;
        if !self.de_casa || self.propio.contestando() {
            return None;
        }
        if config.motor_elegido {
            return Some(AssistantConfig {
                chat_url: config.direccion_elegida.clone()?,
                chat_model: config.modelo_elegido.clone()?,
                chat_key: None,
                ..config.clone()
            });
        }
        self.propio.ya_cargado(&config.chat_model).await
    }

    /// Le pregunta por algo que la persona tiene abierto. Ahí también vale el de Internet que haya elegido, por donde sale la app: por
    /// Tor en privado. Nada, si el suyo no está puesto o está con ella.
    pub(crate) async fn preguntar<T, F: Future<Output = Result<T, ChatError>>>(
        &self,
        pedir: impl Fn(AssistantConfig) -> F,
    ) -> Option<Result<T, ChatError>> {
        if self.de_casa {
            return Some(pedir(self.libre().await?).await);
        }
        Some(
            self.propio
                .atender(self.config.clone(), |_| {}, pedir)
                .await,
        )
    }
}

/// Se puede traducir en este Mac.
pub(crate) fn traduce(s: &State) -> bool {
    s.lengua.de_muestra || programa(s).is_some()
}

/// Pregunta a macOS qué idiomas hay, una vez: contesta en un momento, pero no en el hilo de la interfaz.
pub(crate) fn preguntar(s: &mut State) {
    let Some(programa) = programa(s).filter(|_| !s.lengua.pedidos) else {
        return;
    };
    s.lengua.pedidos = true;
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        match programa.idiomas().await {
            Ok(idiomas) => buzon.enviar(Evento::Lengua(idiomas)),
            Err(e) => undaload_sistema::diario::anotar("lengua", e),
        }
    });
}

/// macOS ha contestado.
pub(crate) fn recibir(s: &mut State, idiomas: Idiomas) {
    s.lengua.idiomas = Some(idiomas);
}

/// Al idioma que haya elegido la persona o, sin elegir, al de la app.
pub(crate) fn a_cual(s: &State) -> String {
    let suyo = &s.preferencias.traducir_a;
    if !suyo.is_empty() {
        return suyo.clone();
    }
    match undaload_idioma::actual() {
        undaload_idioma::Idioma::Ingles => "en",
        undaload_idioma::Idioma::Chino => "zh",
        _ => "es",
    }
    .to_owned()
}

/// Por qué no hay traducción, y si se arregla en Ajustes del Sistema.
pub(crate) fn por_que_no(no: &NoTraduce, a: &str) -> (String, bool) {
    let en = idioma_en_frase;
    match no {
        NoTraduce::Igual => (tf!("Ya está en {}. Elige otro idioma.", en(a)), false),
        NoTraduce::NoSeSabe => (
            t!("No se sabe en qué idioma está. Selecciona un trozo más largo.").to_owned(),
            false,
        ),
        NoTraduce::Falta(cual) => (
            tf!(
                "macOS aún no tiene descargados el {} o el {}. Se añaden en Ajustes del Sistema, en «Idioma y región», \
                 en «Idiomas de traducción».",
                en(cual),
                en(a)
            ),
            true,
        ),
        NoTraduce::NoSabe(cual) => (
            tf!("macOS no sabe traducir del {} al {}.", en(cual), en(a)),
            false,
        ),
        NoTraduce::Fallo(_) => (t!("macOS no ha podido traducirlo").to_owned(), false),
    }
}
