//! Buscar más webs a fondo: la persona dice qué le gusta y se miran hasta [`TOPE`] webs mientras ella sigue con lo suyo. Se
//! prueban igual que las que busca el asistente ([`crate::agente::investigar`]), aparte y sin sus cuentas, y no se añade
//! ninguna sin que la elija.
//!
//! No necesita el modelo. Va de dos en dos, se para con poca batería y no sigue al volver a abrir la app.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rune::TextEdit;
use undaload_brain::agente::orden::QueBusca;
use undaload_sources::propio::NoVale;
use undaload_sources::{rank, veto};

use crate::agente::investigar::{self, Candidata, No};
use crate::agente::ojos::{Abiertos, EnLaJaula};
use crate::consultor::InfraRed;
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::fuente_nueva::Propuesta;
use crate::runtime::{Buzon, Evento, preferir};
use crate::state::{State, Tono};
use crate::webs;

/// Webs que se miran en una vez.
pub const TOPE: usize = 40;
/// A la vez.
const JUNTAS: usize = 2;
/// Entre una consulta al buscador y la siguiente.
const CALMA: Duration = Duration::from_secs(6);
/// Cada cuánto se mira si ya hay batería.
const ENTRE_MIRADAS: Duration = Duration::from_secs(60);
const PLAZO_DE_UNA: Duration = Duration::from_secs(45);

/// Algo que le puede gustar a quien la usa.
pub struct Tema {
    pub id: &'static str,
    /// Cómo se pide al buscador, en español y en otros idiomas.
    dichos: [&'static str; 5],
    /// Con qué se prueba: dos cosas que tiene cualquier web de eso, en español y en inglés.
    palabras: [&'static str; 2],
}

const fn tema(id: &'static str, dichos: [&'static str; 5], palabras: [&'static str; 2]) -> Tema {
    Tema {
        id,
        dichos,
        palabras,
    }
}

/// Los que se ofrecen, en el orden en que se ven.
pub const TEMAS: [Tema; 14] = [
    tema(
        "libros",
        [
            "biblioteca digital de libros",
            "free digital library books",
            "bibliothèque numérique livres",
            "digitale Bibliothek Bücher",
            "biblioteca digital livros",
        ],
        ["historia", "history"],
    ),
    tema(
        "musica",
        [
            "archivo de música libre",
            "free music archive",
            "musique libre à télécharger",
            "freie Musik Archiv",
            "arquivo de música livre",
        ],
        ["guitarra", "guitar"],
    ),
    tema(
        "cine",
        [
            "archivo de cine de dominio público",
            "public domain film archive",
            "archives de films domaine public",
            "gemeinfreie Filme Archiv",
            "arquivo de filmes de domínio público",
        ],
        ["documental", "documentary"],
    ),
    tema(
        "juegos",
        [
            "juegos libres para descargar",
            "free open source games",
            "jeux libres à télécharger",
            "freie Spiele Download",
            "jogos livres para baixar",
        ],
        ["aventura", "adventure"],
    ),
    tema(
        "programas",
        [
            "programas libres para descargar",
            "free open source software directory",
            "annuaire de logiciels libres",
            "freie Software Verzeichnis",
            "diretório de software livre",
        ],
        ["editor", "editor"],
    ),
    tema(
        "mapas",
        [
            "archivo de mapas antiguos",
            "historical maps archive",
            "cartes anciennes numérisées",
            "historische Karten Archiv",
            "arquivo de mapas antigos",
        ],
        ["ciudad", "city"],
    ),
    tema(
        "partituras",
        [
            "partituras de dominio público",
            "public domain sheet music",
            "partitions domaine public",
            "gemeinfreie Noten",
            "partituras de domínio público",
        ],
        ["piano", "piano"],
    ),
    tema(
        "laminas",
        [
            "fotografías y láminas de dominio público",
            "public domain images archive",
            "images domaine public",
            "gemeinfreie Bilder Archiv",
            "imagens de domínio público",
        ],
        ["flores", "flowers"],
    ),
    tema(
        "sonidos",
        [
            "archivo de sonidos y radio",
            "free sound and radio archive",
            "archives sonores et radio",
            "Klangarchiv und Radio",
            "arquivo de sons e rádio",
        ],
        ["lluvia", "rain"],
    ),
    tema(
        "manuales",
        [
            "archivo de manuales",
            "user manuals archive",
            "manuels d'utilisation archive",
            "Bedienungsanleitungen Archiv",
            "arquivo de manuais",
        ],
        ["radio", "radio"],
    ),
    tema(
        "ciencia",
        [
            "artículos científicos en abierto",
            "open access scientific papers",
            "articles scientifiques en accès ouvert",
            "Open Access wissenschaftliche Artikel",
            "artigos científicos de acesso aberto",
        ],
        ["agua", "water"],
    ),
    tema(
        "clases",
        [
            "recursos educativos abiertos",
            "open educational resources",
            "ressources éducatives libres",
            "freie Bildungsmaterialien",
            "recursos educacionais abertos",
        ],
        ["matemáticas", "mathematics"],
    ),
    tema(
        "manualidades",
        [
            "patrones y planos libres",
            "free patterns and plans",
            "patrons gratuits",
            "freie Schnittmuster und Baupläne",
            "moldes e projetos livres",
        ],
        ["vestido", "dress"],
    ),
    tema(
        "local",
        [
            "archivo de historia local",
            "local history archive",
            "archives d'histoire locale",
            "Archiv Lokalgeschichte",
            "arquivo de história local",
        ],
        ["pueblo", "town"],
    ),
];

/// Cómo se llama uno, para la persona.
#[must_use]
pub fn nombre(id: &str) -> &'static str {
    match id {
        "libros" => t!("Libros"),
        "musica" => t!("Música"),
        "cine" => t!("Cine y series"),
        "juegos" => t!("Juegos"),
        "programas" => t!("Programas"),
        "mapas" => t!("Mapas"),
        "partituras" => t!("Partituras"),
        "laminas" => t!("Fotos y láminas"),
        "sonidos" => t!("Radio y sonidos"),
        "manuales" => t!("Manuales"),
        "ciencia" => t!("Ciencia"),
        "clases" => t!("Clases y cursos"),
        "manualidades" => t!("Manualidades"),
        _ => t!("Historia local"),
    }
}

/// Una que vale, con su casilla.
#[derive(Clone, Debug)]
pub struct Vale {
    /// De qué tema es, dicho para la persona.
    pub tema: String,
    pub web: Propuesta,
    pub marcada: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Fase {
    #[default]
    Buscando,
    /// Al Mac le queda poca batería.
    EnPausa,
    /// Lo ha parado la persona.
    Parado,
    Acabado,
    /// Las que se han añadido: se pueden quitar todas.
    Puestas(Vec<String>),
}

/// Un encargo.
#[derive(Debug, Default)]
pub struct Trabajo {
    pub(crate) vez: u64,
    pub temas: Vec<String>,
    pub hay: usize,
    pub van: usize,
    pub valen: Vec<Vale>,
    pub fase: Fase,
    pub(crate) alto: Arc<AtomicBool>,
}

#[derive(Debug, Default)]
pub struct MasWebs {
    /// Se están eligiendo los temas.
    pub eligiendo: bool,
    pub marcados: BTreeSet<&'static str>,
    pub otra: TextEdit,
    pub trabajo: Option<Trabajo>,
}

/// Lo que cuenta el trabajo. Lo primero es de qué encargo.
#[derive(Debug)]
pub enum Noticia {
    Hay(u64, usize),
    Va(u64),
    /// Uno de los sitios conocidos, y si iba.
    Conocida(u64, String, bool),
    Vale(u64, String, Box<Propuesta>),
    Pausa(u64, bool),
    Acaba(u64),
}

/// Fuentes encendidas ahora: las que trae la app y las de la persona.
#[must_use]
pub fn cuantas(s: &State) -> usize {
    crate::consultor::encendidas_de_serie(s) + webs::encendidas(s).len()
}

/// Ya ha salido la primera vez: no vuelve sola.
pub fn encuentro_visto(s: &mut State) {
    if !s.preferencias.encuentro_visto {
        preferir(s, |p| p.encuentro_visto = true);
    }
}

pub fn ahora_no(s: &mut State) {
    s.mas_webs.eligiendo = false;
    // El botón se lleva el cursor al pulsarlo: vuelve al buscador, donde estaba.
    if crate::vista::undine::gesto::acabar(s) {
        s.foco = Some("consulta");
    }
    encuentro_visto(s);
}

/// Enseña los temas.
pub fn elegir(s: &mut State) {
    encuentro_visto(s);
    // Los temas y la lista no caben debajo del buscador: siguen en su sitio de siempre.
    crate::vista::undine::gesto::acabar_e_ir(s, crate::state::Pantalla::Fuentes);
    let en_ello = |t: &Trabajo| matches!(t.fase, Fase::Buscando | Fase::EnPausa);
    if !s.mas_webs.trabajo.as_ref().is_some_and(en_ello) {
        s.mas_webs.trabajo = None;
        s.mas_webs.eligiendo = true;
    }
}

pub fn alternar_tema(s: &mut State, id: &'static str) {
    let m = &mut s.mas_webs.marcados;
    if !m.remove(id) {
        m.insert(id);
    }
}

/// Un tema por mirar: cómo se dice, qué se pide al buscador y con qué se prueba.
struct Encargo {
    nombre: String,
    consultas: Vec<String>,
    que: QueBusca,
}

/// En qué idioma está la app, por su sitio en [`Tema::dichos`]. Con el suyo y en inglés basta para empezar; los demás salen si
/// queda sitio.
fn consultas(t: &Tema) -> Vec<String> {
    let suyo = usize::from(crate::idioma::region_del_mac().starts_with("en"));
    let otro = 1 - suyo;
    [suyo, otro]
        .into_iter()
        .chain(2..t.dichos.len())
        .map(|i| t.dichos[i].to_owned())
        .collect()
}

/// Empieza con lo marcado y lo escrito.
pub fn empezar(s: &mut State) {
    let otra = s.mas_webs.otra.text.trim().to_owned();
    let marcados: Vec<&Tema> = TEMAS
        .iter()
        .filter(|t| s.mas_webs.marcados.contains(t.id))
        .collect();
    let mut encargos: Vec<Encargo> = marcados
        .into_iter()
        .map(|t| Encargo {
            nombre: nombre(t.id).to_owned(),
            consultas: consultas(t),
            que: QueBusca {
                texto: t.palabras[0].to_owned(),
                en_ingles: Some(t.palabras[1].to_owned()),
                donde: Vec::new(),
            },
        })
        .collect();
    encargos.extend(de_lo_escrito(&otra));
    lanzar(s, encargos);
}

/// Los temas que ha dicho la persona hablando.
pub fn empezar_con(s: &mut State, dichos: &str) -> Result<(), String> {
    let encargos = de_lo_escrito(dichos);
    if encargos.is_empty() {
        return Err("Falta «texto»: de qué quiere webs.".to_owned());
    }
    if encargos
        .iter()
        .any(|e| rank::consulta_vetada(&e.nombre, None))
    {
        return Err(veto::NO.to_owned());
    }
    encuentro_visto(s);
    lanzar(s, encargos);
    Ok(())
}

/// «Setas, trenes y relojes»: tres temas, tal como los dice.
fn de_lo_escrito(texto: &str) -> Vec<Encargo> {
    /// Con más, a cada uno le tocarían muy pocas webs.
    const CABEN: usize = 6;
    texto
        .split([',', ';', '\n'])
        .flat_map(|t| t.split(" y "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .take(CABEN)
        .map(|t| Encargo {
            nombre: crate::formato::mayuscula(t),
            consultas: vec![t.to_owned()],
            que: QueBusca {
                texto: t.to_owned(),
                ..QueBusca::default()
            },
        })
        .collect()
}

fn lanzar(s: &mut State, encargos: Vec<Encargo>) {
    if encargos.is_empty() {
        return;
    }
    if encargos
        .iter()
        .any(|e| rank::consulta_vetada(&e.nombre, None))
    {
        return s.avisar(Tono::Mal(Sujeto::LaApp), veto::NO);
    }
    parar(s);
    let vez = s.entorno.numero();
    let trabajo = Trabajo {
        vez,
        temas: encargos.iter().map(|e| e.nombre.clone()).collect(),
        ..Trabajo::default()
    };
    let alto = trabajo.alto.clone();
    s.mas_webs.trabajo = Some(trabajo);
    s.mas_webs.eligiendo = false;
    s.mas_webs.marcados.clear();
    s.mas_webs.otra = TextEdit::new("");
    let quien = Quien {
        vez,
        ya: investigar::las_que_tiene(s),
        caidas: investigar::caidas(s),
        buscador: investigar::su_buscador(s),
        ojos: EnLaJaula::con(s, Abiertos::default()).map(Arc::new),
        infra: s.entorno.infra.clone(),
        buzon: s.entorno.buzon(),
        alto,
    };
    s.entorno.lanzar(quien.trabaja(encargos));
}

/// Para el que haya. Lo encontrado se queda para elegir.
pub fn parar(s: &mut State) {
    if let Some(t) = &mut s.mas_webs.trabajo
        && matches!(t.fase, Fase::Buscando | Fase::EnPausa)
    {
        t.alto.store(true, Ordering::Relaxed);
        t.fase = Fase::Parado;
    }
}

/// Se quita de la vista lo que quede del último.
pub fn cerrar(s: &mut State) {
    parar(s);
    s.mas_webs.trabajo = None;
    s.mas_webs.eligiendo = false;
}

pub fn marcar(s: &mut State, i: usize) {
    let t = s.mas_webs.trabajo.as_mut();
    if let Some(v) = t.and_then(|t| t.valen.get_mut(i)) {
        v.marcada = !v.marcada;
    }
}

/// Añade las marcadas, todas de una vez.
pub fn anadir(s: &mut State) {
    let Some(t) = &s.mas_webs.trabajo else { return };
    let marcadas: Vec<Propuesta> = t
        .valen
        .iter()
        .filter(|v| v.marcada)
        .map(|v| v.web.clone())
        .collect();
    let (mut puestas, mut no) = (Vec::new(), None);
    for p in marcadas {
        let Some(h) = p.probada().cloned() else {
            continue;
        };
        match webs::anadir(s, &p.id, h) {
            Ok(id) if id == p.id => puestas.push(id),
            Ok(_) => {}
            Err(motivo) => no = Some((Sujeto::llamado(&p.nombre), motivo)),
        }
    }
    if let Some((cual, motivo)) = no {
        s.avisar(Tono::Mal(cual), motivo);
    }
    if let Some(t) = s.mas_webs.trabajo.as_mut().filter(|_| !puestas.is_empty()) {
        t.fase = Fase::Puestas(puestas);
    }
}

/// Las quita todas: se acaban de añadir y no tienen nada suyo que guardar.
pub fn deshacer(s: &mut State) {
    let Some(t) = &mut s.mas_webs.trabajo else {
        return;
    };
    if let Fase::Puestas(ids) = std::mem::replace(&mut t.fase, Fase::Acabado) {
        let con_clave: Vec<String> = s
            .preferencias
            .webs
            .iter()
            .filter(|b| b.con_cuenta && ids.contains(&b.id))
            .map(|b| b.id.clone())
            .collect();
        preferir(s, |p| {
            p.webs.retain(|b| !ids.contains(&b.id));
            // Si se está guardando aún en el Llavero, se borra otra vez al abrir.
            p.por_olvidar.extend(con_clave.iter().cloned());
        });
        for id in &ids {
            if con_clave.contains(id) {
                webs::olvidar_lo_suyo(s, id);
            } else {
                s.entorno.infra.vivas().olvidar(id);
            }
        }
    }
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    let de = match &noticia {
        Noticia::Hay(v, _)
        | Noticia::Va(v)
        | Noticia::Conocida(v, ..)
        | Noticia::Vale(v, ..)
        | Noticia::Pausa(v, _)
        | Noticia::Acaba(v) => *v,
    };
    if let Noticia::Conocida(_, donde, va) = &noticia {
        let suya = std::slice::from_ref(donde);
        let (no, si): (&[String], &[String]) = if *va { (&[], suya) } else { (suya, &[]) };
        return investigar::apuntar_caidas(s, no, si);
    }
    let apagado = crate::adultos::apagado(s);
    let Some(t) = s
        .mas_webs
        .trabajo
        .as_mut()
        .filter(|t| t.vez == de && matches!(t.fase, Fase::Buscando | Fase::EnPausa))
    else {
        return;
    };
    match noticia {
        Noticia::Hay(_, hay) => t.hay = hay,
        Noticia::Va(_) => t.van += 1,
        Noticia::Conocida(..) => {}
        Noticia::Vale(_, tema, web) => {
            let Some(h) = web.probada() else { return };
            if apagado && h.es_adulta() {
                return;
            }
            // Las que no dan el archivo se ven, y las elige ella.
            let marcada = h.se_baja();
            t.valen.push(Vale {
                tema,
                web: *web,
                marcada,
            });
        }
        Noticia::Pausa(_, si) => t.fase = if si { Fase::EnPausa } else { Fase::Buscando },
        Noticia::Acaba(_) => {
            t.fase = Fase::Acabado;
            avisar(s);
        }
    }
}

/// Lo dice donde la persona esté. Fuera de la app, sin decir de qué eran.
pub(crate) fn avisar(s: &mut State) {
    let dicho = t!("Ya he buscado más webs. Elige cuáles se añaden.");
    s.anuncios.push(dicho.to_owned());
    if s.pantalla != crate::state::Pantalla::Fuentes {
        s.poner_aviso(Aviso {
            texto: dicho.to_owned(),
            detalle: String::new(),
            tono: Tono::Bien,
            hasta: None,
            lleva: Some(Lleva::Fuentes),
        });
    }
    if s.preferencias.avisar {
        let aviso = crate::avisos_del_mac::AvisoDelMac::nuevo(
            "mas-webs",
            dicho,
            "",
            crate::avisos_del_mac::Destino::Fuentes,
        );
        crate::sistema::avisar(s.permiso_avisos, &aviso);
    }
}

/// Quien hace el trabajo, con lo que necesita de la app.
struct Quien {
    vez: u64,
    ya: Vec<String>,
    caidas: BTreeSet<String>,
    buscador: undaload_navega::direccion::Buscador,
    ojos: Option<Arc<EnLaJaula>>,
    infra: Arc<InfraRed>,
    buzon: Buzon,
    alto: Arc<AtomicBool>,
}

impl Quien {
    fn parado(&self) -> bool {
        self.alto.load(Ordering::Relaxed)
    }

    fn dice(&self, que: Noticia) {
        self.buzon.enviar(Evento::MasWebs(que));
    }

    /// Los suyos, si nadie ha puesto otros: así los de una búsqueda no se cierran a medias.
    fn con_ojos(&self) {
        let vivas = self.infra.vivas();
        if vivas.ojos().is_none() {
            vivas.poner_ojos(self.ojos.clone());
        }
    }

    /// Espera mientras no haya energía. Dice si se puede seguir.
    async fn con_energia(&self) -> bool {
        let poca = || async {
            tokio::task::spawn_blocking(crate::bandeja::vivo::queda_poca_energia)
                .await
                .unwrap_or_default()
        };
        if poca().await {
            self.dice(Noticia::Pausa(self.vez, true));
            while !self.parado() && poca().await {
                tokio::time::sleep(ENTRE_MIRADAS).await;
            }
            self.dice(Noticia::Pausa(self.vez, false));
        }
        !self.parado()
    }

    async fn trabaja(self, encargos: Vec<Encargo>) {
        let este = Arc::new(self);
        let todas = este.a_quien(encargos).await;
        este.dice(Noticia::Hay(este.vez, todas.len()));
        let mut tareas = tokio::task::JoinSet::new();
        for (n, (tema, c)) in todas.into_iter().enumerate() {
            while tareas.len() >= JUNTAS {
                let _ = tareas.join_next().await;
            }
            if !este.con_energia().await {
                break;
            }
            este.con_ojos();
            let yo = este.clone();
            tareas.spawn(async move {
                let prueba = investigar::probar(n, &c, &yo.infra);
                let fin = tokio::time::timeout(PLAZO_DE_UNA, prueba).await;
                if let Some(donde) = c.se_conoce() {
                    let va = matches!(fin, Ok(Ok(_) | Err(No::SinNada | No::PideCuenta)));
                    yo.dice(Noticia::Conocida(yo.vez, donde.to_owned(), va));
                }
                if let Ok(Ok((_, web))) = fin {
                    yo.dice(Noticia::Vale(yo.vez, tema, Box::new(web)));
                }
                yo.dice(Noticia::Va(yo.vez));
            });
        }
        while tareas.join_next().await.is_some() {}
        if let Some(ojos) = &este.ojos {
            este.infra.vivas().soltar_ojos(ojos);
        }
        este.dice(Noticia::Acaba(este.vez));
    }

    /// A qué webs preguntar: de cada tema las conocidas y, con lo que quede, las que salgan en el buscador.
    async fn a_quien(&self, encargos: Vec<Encargo>) -> Vec<(String, Candidata)> {
        let cada_uno = (TOPE / encargos.len().max(1)).max(1);
        let mut todas: Vec<(String, Candidata)> = Vec::new();
        // Si el buscador quiere ver a una persona no se le pregunta más.
        let mut se_puede = true;
        for e in encargos {
            let hasta = (todas.len() + cada_uno).min(TOPE);
            for c in investigar::conocidas(&e.que, &self.caidas) {
                if todas.len() < hasta && !self.repetida(&todas, &c) {
                    todas.push((e.nombre.clone(), c));
                }
            }
            for consulta in &e.consultas {
                if !se_puede || todas.len() >= hasta || !self.con_energia().await {
                    break;
                }
                self.con_ojos();
                match investigar::en_el_buscador(&self.buscador.buscar(consulta), &self.infra).await
                {
                    Ok(salen) => {
                        for w in salen {
                            let c = Candidata::que_sale(w, &e.que);
                            if todas.len() < hasta && !self.repetida(&todas, &c) {
                                todas.push((e.nombre.clone(), c));
                            }
                        }
                    }
                    Err(NoVale::PidePersona) => se_puede = false,
                    Err(_) => {}
                }
                self.dice(Noticia::Hay(self.vez, todas.len()));
                tokio::time::sleep(CALMA).await;
            }
        }
        todas
    }

    fn repetida(&self, todas: &[(String, Candidata)], c: &Candidata) -> bool {
        c.no_sirve(&self.ya) || todas.iter().any(|(_, t)| t.es_la_misma(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_escrito_se_parte_en_temas_y_va_tal_cual() {
        let temas = |t: &str| -> Vec<String> {
            de_lo_escrito(t).into_iter().map(|e| e.que.texto).collect()
        };
        assert_eq!(
            temas("setas, trenes de vapor y relojes"),
            ["setas", "trenes de vapor", "relojes"]
        );
        assert!(temas("  ,  ").is_empty());
        assert_eq!(temas(&"a,".repeat(30)).len(), 6);
    }

    /// «Deshacer» no deja su clave en el Llavero, y las demás siguen como estaban.
    #[test]
    fn deshacer_borra_tambien_su_clave() {
        use undaload_sources::propio::{Buscador as Web, Forma};
        let llavero = rune::credentials::Credentials::memory();
        let base = std::env::temp_dir().join(format!("undaload-deshacer-{}", std::process::id()));
        let entorno = crate::runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"));
        let mut s = State {
            entorno: entorno
                .expect("entorno")
                .sin_internet()
                .con_llavero(llavero.clone()),
            ..State::default()
        };
        let hay = |id: &str| {
            let suya = llavero.read_account(crate::runtime::LLAVERO, &webs::en_el_llavero(id));
            suya.expect("se lee").is_some()
        };
        let espera = |que: &dyn Fn() -> bool| {
            let tope = std::time::Instant::now() + Duration::from_secs(20);
            while !que() {
                assert!(std::time::Instant::now() < tope, "no llega");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        for id in ["web-1", "web-2"] {
            let web = Web {
                id: id.into(),
                ..Web::de(
                    format!("https://{id}.example/?q={{palabras}}"),
                    Forma::Canal,
                )
            };
            preferir(&mut s, |p| p.webs.push(web));
            let (_, clave) = webs::separar(&format!("https://{id}.example/?apikey=secreto"));
            let suyo = webs::Acceso::nuevo(&format!("https://{id}.example/"), clave.expect("va"));
            webs::guardar_acceso(&mut s, id, suyo);
            espera(&|| hay(id));
        }
        s.mas_webs.trabajo = Some(Trabajo {
            fase: Fase::Puestas(vec!["web-1".into()]),
            ..Trabajo::default()
        });
        deshacer(&mut s);
        espera(&|| !hay("web-1"));
        assert!(hay("web-2"), "la otra no se toca");
        assert!(s.entorno.infra.vivas().acceso("web-1").is_none());
        assert!(s.entorno.infra.vivas().acceso("web-2").is_some());
        assert_eq!(s.preferencias.webs.len(), 1);
        let _ = std::fs::remove_dir_all(base);
    }

    /// Cada tema tiene su nombre y no se repite, y se pide en todos los idiomas.
    #[test]
    fn los_temas_estan_enteros() {
        let ids: BTreeSet<_> = TEMAS.iter().map(|t| t.id).collect();
        let nombres: BTreeSet<_> = TEMAS.iter().map(|t| nombre(t.id)).collect();
        assert_eq!((ids.len(), nombres.len()), (TEMAS.len(), TEMAS.len()));
        for t in &TEMAS {
            assert_eq!(consultas(t).len(), 5, "{}", t.id);
            assert!(!rank::consulta_vetada(t.dichos[0], None), "{}", t.id);
        }
    }
}
