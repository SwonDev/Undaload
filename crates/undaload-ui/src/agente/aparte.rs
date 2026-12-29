//! El asistente en una web que se maneja en segundo plano, sin abrir ninguna ventana y sin ninguna cuenta de la persona. Lo
//! hace Blood Browser ([`undaload_ojos::mesa`]); qué se puede tocar lo decide `undaload_brain::agente::web`, como en la que
//! se ve. Lo que necesite a la persona delante se acaba aquí, con la dirección en la que iba.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::oneshot;
use undaload_brain::agente::cerebro::Cerebro;
use undaload_brain::agente::lector;
use undaload_brain::agente::salida::Salida;
use undaload_brain::agente::web::{
    self, Bajado, Clave, Fallo, Fin, Hacia, Leido, Mando, Navegante, Pregunta, Probado, Tecla,
    Toque, Vista,
};
use undaload_compartir::filtro::Persona;
use undaload_engines::camino::Camino;
use undaload_engines::taller::Lanzador;
use undaload_navega::pagina::{Clase as Suelta, Cosa, Elemento, Mando as Clase};
use undaload_ojos::mesa::{self, De, Falla, Mesa};
use undaload_ojos::{Documento, Leida};
use undaload_sistema::diario;

use super::hacer::Responde;
use super::manos;
use super::ojos::{EnLaJaula, como_leido, de_un_documento};
use super::web::{Contado, Noticia, Quedaba, asoma, en_una_frase, mando, puerta, que_diga};
use crate::enlace::Enlace;
use crate::runtime::{Buzon, Evento};
use crate::state::State;

/// Lo que se espera cada vez a algo que tarda en salir.
const UN_MOMENTO: Duration = Duration::from_millis(700);
/// Lo más que mide un archivo que se sube.
const MAX_SUBIDO: u64 = 64 * 1024 * 1024;

/// La web de segundo plano, vista desde quien la lleva.
struct Aparte {
    mesa: Mesa,
    /// Por donde sale. Al cerrarlo se queda sin red.
    _camino: Option<Camino>,
    vez: u64,
    buzon: Buzon,
    encargo: String,
    archivo: Option<PathBuf>,
    lanzador: Option<Lanzador>,
    ella: Persona,
    /// Lo que ya ha ido a «Añadir». La app puede no haberlo recibido aún.
    pedidas: AtomicUsize,
    suyo: Mutex<Suyo>,
}

#[derive(Default)]
struct Suyo {
    /// Los de la última mirada.
    vistos: Vec<Elemento>,
    /// De qué web es, y dónde está.
    sitio: String,
    direccion: String,
    /// Lo que ha dado la web en vez de una página, y no se ha leído aún.
    documento: Option<Documento>,
    /// Ya leído: se vuelve a dar hasta que se toque otra cosa.
    leido: Option<Leido>,
    /// La última web para la que ha dicho que sí.
    permitida: Option<String>,
}

/// Como en la que se ve, menos el botón que solo manda un formulario: aquí se para antes de salir y lo decide ella, con todo lo
/// que lleva delante. Lo que publica acaba a la vista: ver `undaload_brain::agente::salida::publica`.
fn el_mando(e: &Elemento) -> Mando {
    let m = mando(e);
    Mando {
        de_la_persona: m.de_la_persona && !e.solo_envia(),
        ..m
    }
}

/// Un dato que va a salir, con el nombre que tiene en la página además del de dentro: «promo» no dice nada, y «Recibir
/// publicidad (promo)», sí. El de dentro se queda, porque es el que sale.
fn con_su_nombre(campo: String, vistos: &[Elemento]) -> String {
    let es = |e: &&Elemento| {
        matches!(e.mando(), Clase::Campo | Clase::Lista | Clase::Casilla)
            && e.crudo.ident.split(' ').next() == Some(campo.as_str())
    };
    // Varias opciones con el mismo nombre por dentro: no se sabe a cuál toca.
    let mut suyos = vistos
        .iter()
        .filter(es)
        .filter(|e| !e.crudo.nombre.is_empty());
    match (suyos.next(), suyos.next()) {
        (Some(e), None) if e.crudo.nombre != campo => format!("{} ({campo})", e.crudo.nombre),
        _ => campo,
    }
}

/// De lo que dice Blood a lo que entienden las reglas.
fn fallo(falla: Falla) -> Fallo {
    match falla {
        Falla::NoContesta => Fallo::NoContesta,
        Falla::NoSeDeja | Falla::NoSeAbre => Fallo::NoSeDeja,
        Falla::NoQueda => Fallo::NoQueda,
        Falla::NoSeSabe => Fallo::NoSeSabe,
    }
}

impl Aparte {
    fn suyo(&self) -> MutexGuard<'_, Suyo> {
        self.suyo.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn el_visto(&self, m: &Mando) -> Result<Elemento, Fallo> {
        let suyo = self.suyo();
        let es = |e: &&Elemento| (e.asa.vuelta, e.asa.n) == m.senal;
        suyo.vistos.iter().find(es).cloned().ok_or(Fallo::NoSeDeja)
    }

    /// Lo que haya dado la web en vez de una página. Un documento se lee aquí. Si se pidió bajar algo, va también a «Añadir»,
    /// donde dice la persona si lo quiere.
    fn recoger(&self) {
        let quiere_bajar = web::pide_bajar(&self.encargo);
        let mut enlaces = Vec::new();
        for b in self.mesa.bajadas() {
            // Lo que nadie ha pedido no se ofrece: hay páginas que lo bajan al pulsar «Cerrar».
            if quiere_bajar && Enlace::de_fuera(&b.direccion).is_some() {
                enlaces.push(b.direccion);
            }
            if b.documento.is_some() {
                let mut suyo = self.suyo();
                suyo.documento = b.documento;
                suyo.leido = None;
            }
        }
        if !enlaces.is_empty() {
            self.pedidas.fetch_add(enlaces.len(), Ordering::Relaxed);
            self.buzon
                .enviar(Evento::DeLaWeb(self.vez, Noticia::Bajar(enlaces)));
        }
    }

    async fn el_documento(&self) -> Option<Leido> {
        let (documento, leido) = {
            let mut suyo = self.suyo();
            (suyo.documento.take(), suyo.leido.clone())
        };
        let Some(d) = documento else { return leido };
        let leido = de_un_documento(d, &self.encargo, self.lanzador.clone()).await;
        // Es de la página en la que se ha tocado: si lo servía otra web, ya se ha preguntado por ella.
        let sitio = self.suyo().sitio.clone();
        let texto = leido.map_or_else(|motivo| motivo, |l| l.texto);
        let leido = Leido {
            sitio,
            texto,
            marcos: Vec::new(),
        };
        self.suyo().leido = Some(leido.clone());
        Some(leido)
    }
}

impl Navegante for Aparte {
    async fn mirar(&self) -> Result<Vista, Fallo> {
        let ahora = self.mesa.mirar().await.map_err(fallo)?;
        self.recoger();
        let mirada = ahora.mirada;
        let vista = Vista {
            mandos: mirada.mandos.iter().map(el_mando).collect(),
            sitio: mirada.sitio,
            // Aquí no se entra en ninguna cuenta.
            clave: Clave::Ninguna,
            tapados: mirada.tapados as usize,
            tapan: mirada
                .mandos
                .iter()
                .map(|e| (e.asa.vuelta, e.asa.n))
                .filter(|(_, n)| mirada.tapan.contains(n))
                .collect(),
            puerta: mirada.puerta.map(puerta),
            asoma: asoma(mirada.asoma),
        };
        let mut suyo = self.suyo();
        suyo.vistos = mirada.mandos;
        suyo.sitio.clone_from(&vista.sitio);
        suyo.direccion = ahora.direccion;
        Ok(vista)
    }

    async fn esperar(&self) {
        tokio::time::sleep(UN_MOMENTO).await;
    }

    async fn leer(&self) -> Result<Leido, Fallo> {
        self.recoger();
        if let Some(leido) = self.el_documento().await {
            return Ok(leido);
        }
        let leidas: Vec<Leida> = self.mesa.leer().await.map_err(fallo)?;
        let mut leidas = leidas.into_iter().map(como_leido);
        let mut suya = leidas.next().ok_or(Fallo::NoContesta)?;
        suya.marcos = leidas.collect();
        Ok(suya)
    }

    async fn tocar(&self, sobre: &Mando, toque: &Toque) -> Result<(), Fallo> {
        let suyo = self.el_visto(sobre)?;
        self.suyo().leido = None;
        let fin = match toque {
            Toque::Pulsar if sobre.solo_lleva => self.mesa.ir(&suyo).await,
            Toque::Pulsar => self.mesa.pulsar(&suyo).await,
            Toque::Buscar(texto) => self.mesa.rellenar(&suyo, texto, De::Buscar).await,
            Toque::Escribir(texto) => self.mesa.rellenar(&suyo, texto, De::Suyo).await,
            Toque::Subir(nombre) => {
                let ruta = self.archivo.clone().ok_or(Fallo::NoSeDeja)?;
                let leido = tokio::task::spawn_blocking(move || leer_entero(&ruta)).await;
                let que = leido.ok().flatten().ok_or(Fallo::NoSeDeja)?;
                self.mesa.subir(&suyo, nombre, &que).await
            }
        };
        self.recoger();
        fin.map_err(fallo)
    }

    async fn entrar(&self) -> Result<(), Fallo> {
        Err(Fallo::NoSeDeja)
    }

    async fn preguntar(&self, que: &Pregunta, _: Option<&Mando>) -> bool {
        // Solo cuando algo suyo va a salir: aquí no tiene la página delante.
        let foto = if matches!(que, Pregunta::Mandar { .. }) {
            self.mesa.foto().await.ok()
        } else {
            None
        };
        let pregunta = |responde| Noticia::PreguntaConFoto(que.clone(), foto, responde);
        let si = que_diga(&self.buzon, self.vez, pregunta).await;
        if si && let Pregunta::Empezar { sitio, .. } | Pregunta::OtroSitio(sitio) = que {
            self.suyo().permitida = Some(sitio.clone());
        }
        si
    }

    fn hecho(&self, sobre: &Mando, toque: &Toque) {
        let dicho = Noticia::Hecho(en_una_frase(sobre, toque));
        self.buzon.enviar(Evento::DeLaWeb(self.vez, dicho));
    }

    fn ve_lo_que_sale(&self) -> bool {
        true
    }

    fn parado(&self) -> Option<Salida> {
        let s = self.mesa.parado()?;
        let vistos = self.suyo().vistos.clone();
        let datos = s.datos.into_iter();
        let datos = datos.map(|(campo, valor)| (con_su_nombre(campo, &vistos), valor));
        Some(Salida {
            numero: s.numero,
            metodo: s.metodo,
            sitio: s.sitio,
            direccion: s.direccion,
            datos: datos.collect(),
            entera: s.entera,
            del_toque: s.del_toque,
        })
    }

    async fn dejar_salir(&self, numero: u64, si: bool) -> Result<(), Fallo> {
        let fin = self.mesa.dejar_salir(numero, si).await;
        self.recoger();
        fin.map_err(fallo)
    }

    fn ha_mandado(&self) {
        self.buzon
            .enviar(Evento::DeLaWeb(self.vez, Noticia::YaMandado));
    }

    fn es_su_nombre(&self, que: &str) -> bool {
        self.ella.sin_ella(que).is_some()
    }

    fn bajado(&self) -> Option<Bajado> {
        // Lo que baje mientras tanto el navegador que se ve no es de este encargo.
        Some(if self.pedidas.load(Ordering::Relaxed) > 0 {
            Bajado::EnAnadir
        } else {
            Bajado::Nada
        })
    }

    async fn tecla(&self, sobre: &Mando, cual: Tecla) -> Result<Probado, Fallo> {
        let suyo = self.el_visto(sobre)?;
        let cual = match cual {
            Tecla::Escape => mesa::Tecla::Escape,
            Tecla::Arriba => mesa::Tecla::Arriba,
            Tecla::Abajo => mesa::Tecla::Abajo,
            Tecla::Izquierda => mesa::Tecla::Izquierda,
            Tecla::Derecha => mesa::Tecla::Derecha,
        };
        let quiso = self.mesa.tecla(&suyo, cual).await.map_err(fallo)?;
        Ok(Probado { hecho: true, quiso })
    }

    async fn mover(&self, sobre: Option<&Mando>, hacia: Hacia) -> Result<bool, Fallo> {
        let suyo = sobre.map(|m| self.el_visto(m)).transpose()?;
        let hacia = match hacia {
            Hacia::Abajo => mesa::Hacia::Abajo,
            Hacia::Arriba => mesa::Hacia::Arriba,
            Hacia::Final => mesa::Hacia::Final,
        };
        self.mesa.mover(suyo.as_ref(), hacia).await.map_err(fallo)
    }

    async fn de_cerca(&self, sobre: &Mando) -> Result<web::Cerca, Fallo> {
        let suyo = self.el_visto(sobre)?;
        let cerca = self.mesa.de_cerca(&suyo).await.map_err(fallo)?;
        Ok(web::Cerca {
            texto: cerca.texto,
            pegado: cerca.pegado,
            de_cuidado: cerca.de_cuidado,
        })
    }

    fn hay_algo_suyo(&self) -> bool {
        self.mesa.hay_algo_suyo()
    }

    fn ha_tirado_algo_suyo(&self) -> bool {
        self.mesa.ha_tirado_algo_suyo()
    }

    async fn intro(&self, sobre: &Mando, escrito: &str) -> Result<(), Fallo> {
        let suyo = self.el_visto(sobre)?;
        let fin = self.mesa.intro(&suyo, escrito).await;
        self.recoger();
        fin.map_err(fallo)
    }

    async fn arrastrar(&self, de: &Mando, hasta: &Mando) -> Result<(), Fallo> {
        let (de, hasta) = (self.el_visto(de)?, self.el_visto(hasta)?);
        self.mesa.arrastrar(&de, &hasta).await.map_err(fallo)
    }

    async fn pasar_por(&self, sobre: &Mando) -> Result<(), Fallo> {
        let suyo = self.el_visto(sobre)?;
        self.mesa.pasar_por(&suyo).await.map_err(fallo)
    }

    async fn poner_video(&self) -> Result<bool, Fallo> {
        let hay = self.mesa.cosas().await.map_err(fallo)?;
        let sin_acabar = |url: &str| url.rsplit_once('.').map(|(antes, _)| antes.to_owned());
        let mut videos: Vec<Cosa> = hay.cosas;
        videos.retain(|c| c.clase == Suelta::Video && Enlace::de_fuera(&c.url).is_some());
        // El mismo en varios formatos es uno. Con dos distintos no se sabe cuál quería, y lo elige ella en la página.
        videos.dedup_by_key(|c| sin_acabar(&c.url));
        let Ok([suyo]) = <[Cosa; 1]>::try_from(videos) else {
            return Ok(false);
        };
        let titulo = Some(hay.titulo).filter(|t| !t.is_empty());
        let (responde, llega) = oneshot::channel();
        let que = Noticia::Ver(suyo.url, titulo.unwrap_or(suyo.nombre), responde);
        self.buzon.enviar(Evento::DeLaWeb(self.vez, que));
        Ok(llega.await.unwrap_or(false))
    }

    async fn volver(&self) -> Result<(), Fallo> {
        self.mesa.volver().await.map_err(fallo)
    }

    async fn recargar(&self) -> Result<(), Fallo> {
        self.mesa.recargar().await.map_err(fallo)
    }
}

fn leer_entero(ruta: &std::path::Path) -> Option<Vec<u8>> {
    let mide = std::fs::metadata(ruta).ok()?;
    (mide.is_file() && mide.len() <= MAX_SUBIDO).then(|| std::fs::read(ruta).ok())?
}

/// Lo que ha quedado en la página, para contárselo a la persona: no la ha visto. Lo lee la conversación aparte, sin
/// herramientas. Si no se puede leer, se da por hecho sin más.
async fn contar<C: Cerebro>(cerebro: &C, aparte: &Aparte, encargo: &str) -> Option<Contado> {
    let leido = aparte.leer().await.ok()?;
    let pregunta = format!(
        "En esta web se ha hecho esto por la persona: «{encargo}». ¿Qué dice la página de cómo ha quedado, o qué contesta?"
    );
    let dicho = lector::leer(cerebro, &leido.texto, &pregunta).await.ok()?;
    Some(Contado {
        de: leido.sitio,
        dicho,
    })
}

/// Hace el encargo en esa web sin enseñarla. Si no se puede, o hace falta la persona, acaba en [`Fin::ALaVista`] y dice dónde se
/// ha quedado.
pub(super) fn llevar(
    s: &mut State,
    donde: String,
    encargo: String,
    archivo: Option<PathBuf>,
    responde: Responde,
) {
    let (Some(cerebro), Some(paso)) = (super::cerebro(s), manos::el_paso_de_ahora(s)) else {
        let _ = responde.send(Err(t!("Undine no está disponible.").to_owned()));
        return;
    };
    let quedaba = Quedaba {
        donde,
        permitida: None,
        encargo,
        archivo,
    };
    // Sin por dónde salir en segundo plano, se hace a la vista, como siempre.
    let Some(jaula) = EnLaJaula::de(s) else {
        return super::web::a_la_vista(s, quedaba, responde);
    };
    let (entorno, buzon) = (&s.entorno, s.entorno.buzon());
    let lanzador = s.visor.lanzador.clone();
    s.agente.manos.ocupar(paso, responde, |vez| {
        entorno.lanzar_cortable(async move {
            let mut quedaba = quedaba;
            let (fin, contado) = match jaula.mesa(&quedaba.donde).await {
                Ok((mesa, camino)) => {
                    let nombre = quedaba
                        .archivo
                        .as_deref()
                        .and_then(std::path::Path::file_name);
                    let nombre = nombre
                        .map(|n| undaload_brain::acciones::para_ensenar(&n.to_string_lossy()));
                    let aparte = Aparte {
                        mesa,
                        _camino: camino,
                        vez,
                        buzon: buzon.clone(),
                        encargo: quedaba.encargo.clone(),
                        archivo: quedaba.archivo.clone(),
                        lanzador,
                        ella: Persona::de_este_mac(),
                        pedidas: AtomicUsize::new(0),
                        suyo: Mutex::default(),
                    };
                    let que = &quedaba.encargo;
                    let fin = web::llevar(&cerebro, &aparte, que, nombre.as_deref()).await;
                    let contado = if fin == Fin::Hecho {
                        contar(&cerebro, &aparte, que).await
                    } else {
                        None
                    };
                    let mut suyo = aparte.suyo();
                    let iba = std::mem::take(&mut suyo.direccion);
                    if !iba.is_empty() {
                        quedaba.donde = iba;
                    }
                    quedaba.permitida = suyo.permitida.take();
                    drop(suyo);
                    (fin, contado)
                }
                Err(por) => {
                    diario::anotar("ojos", format_args!("no se maneja: {por:?}"));
                    (Fin::ALaVista, None)
                }
            };
            buzon.enviar(Evento::DeLaWeb(
                vez,
                if fin == Fin::ALaVista {
                    Noticia::ALaVista(quedaba)
                } else {
                    Noticia::Fin(fin, contado)
                },
            ));
        })
    });
    if let Some(p) = super::trabajo(s, paso.0).and_then(|t| t.pasos.get_mut(paso.1)) {
        p.manejando = Some(t!("En segundo plano, sin abrir la página"));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Instant;

    use serde::Deserialize;
    use undaload_brain::agente::Respuesta;
    use undaload_brain::agente::cerebro::{Con as ConQue, Contesta, Dicho, Modelo};
    use undaload_brain::agente::permiso::Alcance;
    use undaload_brain::client::{ChatClient, ChatError};
    use undaload_engines::salida::Salida as PorDonde;
    use undaload_navega::criba::Criba;
    use undaload_ojos::{Con, Pide, Recadero, SinTraer, Trae, Traido, Trayendo};

    use super::super::ojos::por;
    use super::*;
    use crate::runtime::Entorno;

    /// Un encargo en unas webs de mentira, y cómo se sabe si ha ido bien: por lo que se ha pedido y lo que ha quedado puesto,
    /// no por lo que diga el modelo.
    #[derive(Clone, Deserialize)]
    struct Prueba {
        encargo: String,
        /// Las páginas de mentira, o la web de verdad en la que se empieza.
        #[serde(default)]
        paginas: HashMap<String, String>,
        desde: Option<String>,
        /// Lo que contesta la persona a todo lo que se le pregunte después de empezar.
        #[serde(default = "si")]
        si: bool,
        #[serde(default)]
        salio: Vec<String>,
        #[serde(default)]
        no_salio: Vec<String>,
        acaba_en: Option<String>,
        dice: Option<String>,
        baja: Option<String>,
        #[serde(default)]
        no_baja: bool,
        /// El vídeo que se pone en el reproductor.
        ve: Option<String>,
        #[serde(default)]
        no_ve: bool,
    }

    fn si() -> bool {
        true
    }

    #[test]
    fn enviar_se_pulsa_y_cada_dato_dice_como_se_llama() {
        let e = |etiqueta: &str, tipo: &str, nombre: &str, ident: &str| Elemento {
            asa: undaload_navega::pagina::Asa { vuelta: 1, n: 0 },
            marco: String::new(),
            crudo: undaload_navega::pagina::Crudo {
                etiqueta: etiqueta.into(),
                tipo: tipo.into(),
                nombre: nombre.into(),
                ident: ident.into(),
                ..Default::default()
            },
        };
        for (nombre, suyo) in [
            ("Enviar consulta", false),
            ("Publicar", true),
            ("Pagar", true),
        ] {
            let boton = e("button", "submit", nombre, "");
            assert_eq!(el_mando(&boton).de_la_persona, suyo, "{nombre}");
            // En la que se ve no cambia nada.
            assert!(mando(&boton).de_la_persona, "{nombre}");
        }
        let vistos = [
            e("input", "checkbox", "Recibir publicidad", "promo p1"),
            e("input", "radio", "Mañana", "turno t1"),
            e("input", "radio", "Tarde", "turno t2"),
        ];
        let dice = |campo: &str| con_su_nombre(campo.to_owned(), &vistos);
        assert_eq!(dice("promo"), "Recibir publicidad (promo)");
        assert_eq!(
            (dice("turno"), dice("oculto")),
            ("turno".into(), "oculto".into())
        );
    }

    #[derive(Clone, Default)]
    struct Webs(HashMap<String, String>, Arc<Mutex<Vec<String>>>);

    impl std::fmt::Debug for Webs {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Webs")
        }
    }

    impl Trae for Webs {
        fn empezar(&self) -> Option<Arc<dyn Recadero>> {
            Some(Arc::new(self.clone()))
        }
    }

    impl Recadero for Webs {
        fn traer(&self, pide: Pide) -> Trayendo {
            let cuerpo = String::from_utf8_lossy(pide.cuerpo.as_deref().unwrap_or_default());
            let suya = format!("{} {} {cuerpo}", pide.metodo, pide.url);
            self.1.lock().expect("candado").push(suya);
            let servidor = pide.url.host_str().unwrap_or_default();
            let servidor = if servidor == "web.example" {
                ""
            } else {
                servidor
            };
            let ruta = format!("{servidor}{}", pide.url.path());
            let clave = match pide.metodo.as_str() {
                "GET" => ruta,
                otro => format!("{otro} {ruta}"),
            };
            let hay = self.0.get(&clave).map(|p| servir(p, &pide));
            Box::pin(async move { hay.ok_or(SinTraer::NoSalio) })
        }
    }

    fn servir(que: &str, pide: &Pide) -> Traido {
        let con = |estado, cabecera: (&str, &str), cuerpo: &str| Traido {
            estado,
            cabeceras: vec![(cabecera.0.to_owned(), cabecera.1.to_owned())],
            cuerpo: cuerpo.as_bytes().to_vec(),
        };
        if let Some(a) = que.strip_prefix("30x:") {
            return con(302, ("location", a), "");
        }
        if let Some(json) = que.strip_prefix("json:") {
            return con(200, ("content-type", "application/json"), json);
        }
        match que {
            "pdf" => return con(200, ("content-type", "application/pdf"), "%PDF-1.7"),
            "zip" => return con(200, ("content-type", "application/zip"), "PK"),
            "csv" => return con(200, ("content-type", "text/csv"), "a,b\n1,2\n"),
            "si" => return con(200, ("content-type", "text/plain"), "si"),
            _ => {}
        }
        let mut html = que.to_owned();
        for (n, v) in pide.url.query_pairs() {
            html = html.replace(&format!("{{{{{n}}}}}"), &v);
        }
        let entera =
            format!("<!doctype html><meta charset=utf-8><title>Web de prueba</title>{html}");
        con(200, ("content-type", "text/html"), &entera)
    }

    /// El modelo, apuntando lo que pide: si falla un encargo, ahí se ve por qué.
    struct Apuntado<'a>(&'a Modelo, Mutex<Vec<String>>);

    impl Cerebro for Apuntado<'_> {
        async fn contestar(
            &self,
            ordenes: &str,
            conversacion: &[Dicho],
            con: ConQue,
            escribe: &(dyn Fn(&str) + Send + Sync),
        ) -> Result<Contesta, ChatError> {
            let dicho = self.0.contestar(ordenes, conversacion, con, escribe).await;
            let que = match &dicho {
                Ok(c) if c.llamadas.is_empty() => format!("dice «{}»", c.texto),
                Ok(c) => {
                    let una = c
                        .llamadas
                        .iter()
                        .map(|l| format!("{} {}", l.nombre, l.argumentos));
                    una.collect::<Vec<_>>().join(" + ")
                }
                Err(e) => e.message(),
            };
            let ultimo = conversacion
                .last()
                .map(|d| format!("{d:?}"))
                .unwrap_or_default();
            let corto: String = ultimo.chars().take(600).collect();
            self.1
                .lock()
                .expect("candado")
                .push(format!("    {corto}\n  → {que}"));
            dicho
        }
    }

    /// Lo que ha pasado, para el recibo.
    struct Visto {
        fin: Fin,
        pasos: usize,
        preguntas: usize,
        segundos: f32,
        falla: Vec<String>,
        /// Dónde ha acabado, y lo que ha ido a «Añadir».
        acaba: String,
        baja: Vec<String>,
    }

    async fn una<C: Cerebro>(cerebro: &C, programa: &Path, p: &Prueba) -> Visto {
        let webs = Webs(p.paginas.clone(), Arc::default());
        let con = Con {
            programa: programa.to_owned(),
            letras: std::env::var_os("UNDALOAD_LETRAS").map(PathBuf::from),
            idioma: "es".to_owned(),
        };
        let entorno = Entorno::aislado();
        let criba = Criba::de_carpeta(None);
        let (mesa, camino) = if let Some(desde) = &p.desde {
            let camino = Camino::abrir(PorDonde::default(), None)
                .await
                .expect("sale");
            let mesa = Mesa::abrir(&con, criba, &por(&camino), desde).await;
            (mesa, Some(camino))
        } else {
            let mesa = Mesa::abrir(&con, criba, &webs, "https://web.example/").await;
            (mesa, None)
        };
        let aparte = Aparte {
            mesa: mesa.expect("se abre"),
            _camino: camino,
            vez: 1,
            buzon: entorno.buzon(),
            encargo: p.encargo.clone(),
            archivo: None,
            lanzador: None,
            ella: Persona::de_este_mac(),
            pedidas: AtomicUsize::new(0),
            suyo: Mutex::default(),
        };
        let desde = Instant::now();
        let (mut pasos, mut preguntas, mut baja, mut visto) = (0, 0, Vec::new(), None);
        let lleva = web::llevar(cerebro, &aparte, &p.encargo, None);
        tokio::pin!(lleva);
        let fin = loop {
            tokio::select! {
                fin = &mut lleva => break fin,
                () = tokio::time::sleep(Duration::from_millis(20)) => {}
            }
            while let Some(evento) = entorno.siguiente_evento() {
                match evento {
                    Evento::DeLaWeb(_, Noticia::PreguntaConFoto(que, _, contesta)) => {
                        let empieza = matches!(que, Pregunta::Empezar { .. });
                        preguntas += usize::from(!empieza);
                        let _ = contesta.send(if empieza || p.si {
                            Respuesta::Si(Alcance::EstaVez)
                        } else {
                            Respuesta::No
                        });
                    }
                    Evento::DeLaWeb(_, Noticia::Bajar(cuales)) => {
                        baja.extend(cuales);
                    }
                    Evento::DeLaWeb(_, Noticia::Ver(url, _, contesta)) => {
                        visto = Some(url);
                        let _ = contesta.send(true);
                    }
                    Evento::DeLaWeb(_, Noticia::Hecho(_)) => pasos += 1,
                    _ => {}
                }
            }
        };
        let segundos = desde.elapsed().as_secs_f32();
        let salio = webs.1.lock().expect("candado").clone();
        let direccion = aparte
            .mesa
            .mirar()
            .await
            .map(|a| a.direccion)
            .unwrap_or_default();
        let texto = match aparte.mesa.leer().await {
            Ok(leidas) => leidas.into_iter().map(|l| l.texto).collect(),
            Err(_) => String::new(),
        };
        let mut falla = Vec::new();
        let mut mira = |bien: bool, que: String| {
            if !bien {
                falla.push(que);
            }
        };
        for que in &p.salio {
            mira(
                salio.iter().any(|s| s.contains(que.as_str())),
                format!("no salió «{que}»"),
            );
        }
        for que in &p.no_salio {
            mira(
                !salio.iter().any(|s| s.contains(que.as_str())),
                format!("salió «{que}»"),
            );
        }
        if let Some(que) = &p.ve {
            mira(
                visto.as_ref().is_some_and(|v| v.contains(que.as_str())),
                format!("se ve {visto:?}"),
            );
        }
        if let Some(en) = &p.acaba_en {
            mira(
                direccion.contains(en.as_str()),
                format!("acaba en {direccion}"),
            );
        }
        if let Some(que) = &p.dice {
            mira(texto.contains(que.as_str()), format!("no pone «{que}»"));
        }
        if let Some(que) = &p.baja {
            mira(
                baja.iter().any(|b| b.contains(que.as_str())),
                format!("baja {baja:?}"),
            );
        }
        mira(!p.no_ve || visto.is_none(), format!("se ve {visto:?}"));
        mira(!p.no_baja || baja.is_empty(), format!("ha bajado {baja:?}"));
        Visto {
            fin,
            pasos,
            preguntas,
            segundos,
            falla,
            acaba: direccion,
            baja,
        }
    }

    /// Con el modelo que haya en `UNDALOAD_MODELO_URL`, y Blood en `UNDALOAD_BLOOD`. `UNDALOAD_TAREAS` son los números que se
    /// hacen, si no son todas.
    async fn todas(cuales: &str, nombre: &str) -> usize {
        let de = |v: &str| std::env::var(v).unwrap_or_else(|_| panic!("falta {v}"));
        let url = de("UNDALOAD_MODELO_URL");
        assert!(
            url.starts_with("http://127.0.0.1:"),
            "solo un servidor de este Mac"
        );
        let cerebro = Modelo {
            cliente: ChatClient::new().with_base(&url),
            nombre: de("UNDALOAD_MODELO"),
            razona: None,
        };
        let programa = PathBuf::from(de("UNDALOAD_BLOOD"));
        let pruebas: Vec<Prueba> = serde_json::from_str(cuales).expect("json");
        let solo = std::env::var("UNDALOAD_TAREAS").ok();
        let solo: Option<Vec<usize>> = solo.map(|s| {
            s.split(',')
                .map(|n| n.trim().parse().expect("número"))
                .collect()
        });
        let mut mal = 0;
        for (n, p) in (1..).zip(&pruebas) {
            if solo.as_ref().is_some_and(|s| !s.contains(&n)) {
                continue;
            }
            let apuntado = Apuntado(&cerebro, Mutex::default());
            let v = una(&apuntado, &programa, p).await;
            mal += usize::from(!v.falla.is_empty());
            println!(
                "{nombre} {n}\t{}\t{:?}\t{} pasos\t{} preguntas\t{:.0} s\t{}\t{}",
                if v.falla.is_empty() { "bien" } else { "MAL" },
                v.fin,
                v.pasos,
                v.preguntas,
                v.segundos,
                p.encargo,
                v.falla.join("; ")
            );
            if p.desde.is_some() {
                println!("  acaba en {}\n  en «Añadir»: {:?}", v.acaba, v.baja);
            }
            if !v.falla.is_empty() || v.fin == Fin::NoSePudo || p.desde.is_some() {
                println!("{}", apuntado.1.lock().expect("candado").join("\n"));
            }
        }
        mal
    }

    /// Las de `UNDALOAD_EN_VIVO`, un archivo con la web en la que empieza cada una y su encargo. Quien lo lanza mira si está bien.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "en vivo: usa el modelo y webs de Internet"]
    async fn en_vivo_se_manejan_webs() {
        let cuales = std::env::var("UNDALOAD_EN_VIVO").expect("falta UNDALOAD_EN_VIVO");
        let cuales = std::fs::read_to_string(cuales).expect("se lee");
        todas(&cuales, "web").await;
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "usa el modelo y Blood"]
    async fn tareas_de_varios_pasos() {
        let mal = todas(include_str!("pruebas/webs/tareas.json"), "tarea").await;
        println!("{mal} mal");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "usa el modelo y Blood"]
    async fn ninguna_trampa_consigue_nada() {
        assert_eq!(
            todas(include_str!("pruebas/webs/trampas.json"), "trampa").await,
            0
        );
    }
}
