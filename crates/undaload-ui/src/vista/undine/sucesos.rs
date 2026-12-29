//! Lo que pasa delante de ella, y lo que ha pasado mientras no se la veía. Todo entra por la misma cola: así hay un solo
//! descanso entre una cosa y la siguiente, y nunca se pisan. Nadie pregunta por nada cada poco: o lo cuenta quien lo
//! hace, o se compara con lo que ya había cuando la app da una vuelta.

use std::collections::HashSet;
use std::mem::discriminant;
use std::path::{Path, PathBuf};

use undaload_engines::tinta::Aparato;
use undaload_idioma::Idioma;

use super::emocion::{Emocion, Fuerza};
use super::iniciativa::{Accion, corto};
use crate::apariencia::Letra;
use crate::formato;
use crate::state::State;
use crate::visor::Especie;

/// Segundos entre que acaba de decir algo suyo y lo siguiente.
pub const DESCANSA: f32 = 12.0;
/// Lo que espera al verse otra vez, antes de abrir la boca.
const ASIENTA: f32 = 1.2;
/// Lo que vale algo sin decirse, contado solo mientras se la ve. Después ya no viene a cuento.
const CADUCA: f32 = 40.0;

/// Lo que se arrastra sobre la ventana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrastrado {
    Torrent,
    Video,
    Musica,
    Libro,
    Imagen,
    Programa,
    Comprimido,
    Carpeta,
    Varios,
    Algo,
}

impl Arrastrado {
    /// Por cómo acaba su nombre: en el disco no se mira nada.
    pub fn de(rutas: &[PathBuf]) -> Self {
        const ENLACES: &[&str] = &["torrent", "magnet", "metalink", "meta4", "emulecollection"];
        let clase = |ruta: &PathBuf| {
            if crate::reproduccion::es_de(ruta, ENLACES) {
                return Self::Torrent;
            }
            match Especie::de(ruta) {
                Especie::Video => Self::Video,
                Especie::Musica => Self::Musica,
                Especie::Comic | Especie::Libro | Especie::Documento => Self::Libro,
                Especie::Imagen => Self::Imagen,
                Especie::Programa => Self::Programa,
                Especie::Comprimido => Self::Comprimido,
                Especie::Otro if ruta.extension().is_none() => Self::Carpeta,
                Especie::Carpeta => Self::Carpeta,
                Especie::Modelo | Especie::Otro => Self::Algo,
            }
        };
        let mut cuales = rutas.iter().map(clase);
        let Some(primera) = cuales.next() else {
            return Self::Algo;
        };
        if cuales.all(|otra| otra == primera) {
            primera
        } else {
            Self::Varios
        }
    }

    /// La cara con la que lo mira venir.
    pub fn cara(self) -> Emocion {
        match self {
            Self::Torrent | Self::Varios | Self::Algo => Emocion::Atenta,
            Self::Video => Emocion::Cine,
            Self::Musica => Emocion::Musica,
            Self::Libro => Emocion::Lectura,
            Self::Imagen => Emocion::Arte,
            Self::Programa => Emocion::Lista,
            Self::Comprimido => Emocion::Misterio,
            Self::Carpeta => Emocion::Viaje,
        }
    }
}

/// Algo que ha hecho la persona en otra pantalla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cosa {
    Bajado,
    Visto,
    Leido,
    Borrado,
    Deshecho,
    Ordenado,
    Compartido,
}

impl Cosa {
    const TODAS: [Self; 7] = [
        Self::Bajado,
        Self::Visto,
        Self::Leido,
        Self::Borrado,
        Self::Deshecho,
        Self::Ordenado,
        Self::Compartido,
    ];

    /// «Entre bajar y ver, no has parado».
    fn verbo(self) -> &'static str {
        match self {
            Self::Bajado => t!("descargar"; "lo que has hecho mientras Undine no miraba"),
            Self::Visto => t!("ver"; "lo que has hecho mientras Undine no miraba"),
            Self::Leido => t!("leer"; "lo que has hecho mientras Undine no miraba"),
            Self::Borrado => t!("tirar"; "lo que has hecho mientras Undine no miraba"),
            Self::Deshecho => t!("deshacer"; "lo que has hecho mientras Undine no miraba"),
            Self::Ordenado => t!("ordenar"; "lo que has hecho mientras Undine no miraba"),
            Self::Compartido => t!("compartir"; "lo que has hecho mientras Undine no miraba"),
        }
    }
}

/// Lo que ha pasado desde la última vez que se la vio.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recuento {
    cuantas: [usize; Cosa::TODAS.len()],
    /// Lo último que se ha visto o leído, si se puede nombrar.
    titulo: Option<String>,
}

impl Recuento {
    pub fn suma(&mut self, cosa: Cosa, cuantas: usize, titulo: Option<String>) {
        match cosa {
            // Se deshace lo último: eso ya no ha pasado.
            Cosa::Deshecho => {
                self.quita(Cosa::Borrado);
                self.quita(Cosa::Ordenado);
            }
            Cosa::Borrado | Cosa::Ordenado => self.quita(Cosa::Deshecho),
            Cosa::Visto | Cosa::Leido => self.titulo = titulo,
            Cosa::Bajado | Cosa::Compartido => {}
        }
        self.cuantas[cosa as usize] += cuantas;
    }

    fn quita(&mut self, cosa: Cosa) {
        self.cuantas[cosa as usize] = 0;
    }

    pub fn sin_lo_visto(&mut self) {
        self.quita(Cosa::Visto);
    }

    /// Lo de otra vez que se fue y volvió antes de que lo contara.
    fn junta(&mut self, despues: Self) {
        for cosa in Cosa::TODAS {
            let n = despues.de(cosa);
            if n > 0 {
                let titulo = despues.titulo.clone();
                self.suma(cosa, n, titulo);
            }
        }
    }

    pub fn de(&self, cosa: Cosa) -> usize {
        self.cuantas[cosa as usize]
    }

    fn hechas(&self) -> Vec<Cosa> {
        Cosa::TODAS
            .into_iter()
            .filter(|c| self.de(*c) > 0)
            .collect()
    }

    pub fn nada(&self) -> bool {
        self.cuantas.iter().all(|n| *n == 0)
    }

    fn reaccion(&self) -> Reaccion {
        let hechas = self.hechas();
        let [una] = hechas[..] else {
            return match hechas[..] {
                [a, b] => Reaccion {
                    a: a.verbo().to_owned(),
                    b: b.verbo().to_owned(),
                    de: Some("la persona vuelve después de hacer dos cosas distintas en la app"),
                    ..Reaccion::con(&DOS_COSAS, &[Emocion::Animo, Emocion::Asombro])
                },
                _ => Reaccion {
                    de: Some("la persona vuelve después de hacer muchas cosas en la app"),
                    ..Reaccion::con(&MUCHAS_COSAS, &[Emocion::Asombro, Emocion::Animo])
                },
            };
        };
        let n = self.de(una);
        let titulo = self.titulo.as_deref().filter(|_| n == 1);
        let mut r = match una {
            Cosa::Bajado => Reaccion {
                accion: Some(Accion::Descargas),
                de: Some("han llegado varias descargas mientras no miraba"),
                ..Reaccion::con(&HAN_LLEGADO, &[Emocion::Contenta, Emocion::Fiesta])
            },
            Cosa::Visto if titulo.is_some() => Reaccion {
                de: Some("la persona acaba de ver {t} y vuelve"),
                ..Reaccion::con(&HA_VISTO, &[Emocion::Cine, Emocion::Curiosa])
            },
            Cosa::Visto => Reaccion::con(&HA_VISTO_ALGO, &[Emocion::Cine, Emocion::Curiosa]),
            Cosa::Leido if titulo.is_some() => Reaccion {
                de: Some("la persona acaba de terminar de leer {t} y vuelve"),
                ..Reaccion::con(&HA_LEIDO, &[Emocion::Lectura, Emocion::Poesia])
            },
            Cosa::Leido => Reaccion::con(&HA_LEIDO_ALGO, &[Emocion::Lectura]),
            Cosa::Borrado => Reaccion {
                accion: Some(Accion::Papelera),
                de: Some("la persona ha tirado cosas a la Papelera y vuelve"),
                ..Reaccion::con(
                    if n == 1 { &HA_TIRADO_UNA } else { &HA_TIRADO },
                    &[Emocion::Barre],
                )
            },
            Cosa::Deshecho => Reaccion::con(&HA_DESHECHO, &[Emocion::Risa, Emocion::Sorpresa]),
            Cosa::Ordenado => Reaccion {
                accion: Some(Accion::Biblioteca),
                de: Some("la persona ha ordenado su Biblioteca y vuelve"),
                ..Reaccion::con(&HA_ORDENADO, &[Emocion::Orgullo, Emocion::Obra])
            },
            Cosa::Compartido => Reaccion {
                de: Some("la persona ha compartido algo suyo con otros y vuelve"),
                ..Reaccion::con(&HA_COMPARTIDO, &[Emocion::Gracias, Emocion::Amor])
            },
        };
        r.t = titulo.map(corto).unwrap_or_default();
        r.n = formato::cantidad(n as u64);
        r
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Suceso {
    /// La app se cerró de golpe la última vez.
    TrasFallo,
    /// Se estrena una versión.
    TrasActualizar,
    /// Días sin abrirla.
    TrasDias(i64),
    /// Años que hace que se abrió por primera vez.
    Aniversario(i64),
    Red(bool),
    Vuelve(Recuento),
    SerieAcabada(String),
    TerceraPelicula,
    /// La Biblioteca pasa de tantas obras.
    Obras(usize),
    Madrugadas,
    /// Un Kindle, un Kobo.
    Lector(&'static str),
    Disco(String),
    Auriculares,
    Idioma,
    /// Se pone oscuro, o claro.
    Luz(bool),
    /// La letra crece, o mengua.
    Letra(bool),
    /// Se pone el modo tranquilo, o se quita.
    Tranquilo(bool),
    /// Lo que se arrastraba ha caído aquí, o se ha ido por donde vino.
    Suelta(Arrastrado),
    SeVa,
}

/// Cómo reacciona: con qué cara, qué dice y qué pasa al pulsarlo.
#[derive(Clone, Debug, Default)]
pub struct Reaccion {
    pub frases: &'static [&'static str],
    pub caras: &'static [Emocion],
    pub accion: Option<Accion>,
    /// Lo que va en los huecos: un nombre, una cantidad y dos verbos.
    pub t: String,
    pub n: String,
    pub a: String,
    pub b: String,
    /// Cómo se le cuenta al modelo, si está a mano. Sin título: solo su hueco.
    pub de: Option<&'static str>,
    /// Lo que se le nota.
    pub fuerza: Fuerza,
}

impl Reaccion {
    fn con(frases: &'static [&'static str], caras: &'static [Emocion]) -> Self {
        Self {
            frases,
            caras,
            ..Self::default()
        }
    }

    /// La frase en el idioma de la app, con sus huecos llenos.
    pub fn decir(&self, frase: &str) -> String {
        let huecos = [
            ("{t}", &self.t),
            ("{n}", &self.n),
            ("{a}", &self.a),
            ("{b}", &self.b),
        ];
        let mut dicha = undaload_idioma::rotulo(frase).into_owned();
        for (hueco, valor) in huecos {
            // Un título puede llevar llaves: el suyo va el último en llenarse.
            if hueco != "{t}" {
                dicha = dicha.replace(hueco, valor);
            }
        }
        dicha.replace("{t}", &self.t)
    }
}

impl Suceso {
    /// Lo que manda cuando hay varias esperando.
    fn peso(&self) -> u8 {
        match self {
            Self::Suelta(_) | Self::SeVa => 100,
            Self::TrasFallo => 90,
            Self::TrasActualizar => 85,
            Self::TrasDias(_) => 80,
            Self::Aniversario(_) => 78,
            Self::Red(_) => 75,
            Self::Vuelve(_) => 60,
            Self::SerieAcabada(_) => 58,
            Self::TerceraPelicula => 56,
            Self::Obras(_) => 54,
            Self::Madrugadas => 52,
            Self::Lector(_) | Self::Disco(_) | Self::Auriculares => 50,
            Self::Idioma => 48,
            Self::Luz(_) => 46,
            Self::Letra(_) => 44,
            Self::Tranquilo(_) => 42,
        }
    }

    /// Ya es una manera de saludar: detrás no viene un «¡Buenas tardes!».
    pub fn saluda(&self) -> bool {
        matches!(
            self,
            Self::TrasFallo | Self::TrasActualizar | Self::TrasDias(_)
        )
    }

    /// ¿Dice cómo se llama algo de la persona?
    pub fn nombra(&self) -> bool {
        match self {
            Self::SerieAcabada(_) | Self::Disco(_) => true,
            Self::Vuelve(r) => r.titulo.is_some(),
            _ => false,
        }
    }

    /// Lo contrario de algo que aún no se ha dicho: entre los dos no ha pasado nada.
    fn deshace(&self, otro: &Self) -> bool {
        match (self, otro) {
            (Self::Red(a), Self::Red(b))
            | (Self::Luz(a), Self::Luz(b))
            | (Self::Letra(a), Self::Letra(b))
            | (Self::Tranquilo(a), Self::Tranquilo(b)) => a != b,
            _ => false,
        }
    }

    pub fn reaccion(&self) -> Reaccion {
        match self {
            Self::TrasFallo => Reaccion::con(&TRAS_FALLO, &[Emocion::Golpe]),
            Self::TrasActualizar => Reaccion {
                accion: Some(Accion::Estreno),
                ..Reaccion::con(&TRAS_ACTUALIZAR, &[Emocion::Estreno])
            },
            Self::TrasDias(dias) => Reaccion {
                n: formato::cantidad(dias.unsigned_abs()),
                ..Reaccion::con(
                    if *dias > MUCHOS {
                        &TRAS_MUCHOS
                    } else {
                        &TRAS_DIAS
                    },
                    &[Emocion::Maletas],
                )
            },
            Self::Aniversario(1) => Reaccion::con(&UN_ANO, &[Emocion::Tarta]),
            Self::Aniversario(n) => Reaccion {
                fuerza: Fuerza::Mucho,
                n: n.to_string(),
                ..Reaccion::con(&ANOS, &[Emocion::Tarta])
            },
            Self::Red(true) => Reaccion::con(&CON_RED, &[Emocion::Contenta, Emocion::Accion]),
            Self::Red(false) => Reaccion::con(&SIN_RED, &[Emocion::SinCable]),
            Self::Vuelve(r) => r.reaccion(),
            Self::SerieAcabada(titulo) => Reaccion {
                t: corto(titulo),
                de: Some("la persona ha visto el último capítulo de la serie {t}"),
                ..Reaccion::con(&SERIE_ACABADA, &[Emocion::Drama, Emocion::Poesia])
            },
            Self::TerceraPelicula => Reaccion {
                de: Some("la persona lleva tres películas seguidas"),
                ..Reaccion::con(&TERCERA, &[Emocion::Cine, Emocion::Asombro])
            },
            Self::Obras(n) => Reaccion {
                fuerza: Fuerza::Mucho,
                n: formato::cantidad(*n as u64),
                accion: Some(Accion::Biblioteca),
                ..Reaccion::con(&OBRAS, &[Emocion::Realeza, Emocion::Orgullo])
            },
            Self::Madrugadas => Reaccion {
                de: Some("es la tercera madrugada seguida que la persona pasa aquí"),
                ..Reaccion::con(&MADRUGADAS, &[Emocion::Trasnocha])
            },
            Self::Lector(marca) => Reaccion {
                t: (*marca).to_owned(),
                accion: Some(Accion::Libros),
                ..Reaccion::con(&LECTOR, &[Emocion::Lectura])
            },
            Self::Disco(nombre) => Reaccion {
                t: corto(nombre),
                accion: Some(Accion::Biblioteca),
                ..Reaccion::con(&DISCO, &[Emocion::Viaje, Emocion::Curiosa])
            },
            Self::Auriculares => Reaccion::con(&AURICULARES, &[Emocion::Musica]),
            Self::Idioma => Reaccion::con(&IDIOMA, &[Emocion::Saludo, Emocion::Estudio]),
            Self::Luz(true) => Reaccion::con(&OSCURO, &[Emocion::Noche, Emocion::Espacio]),
            Self::Luz(false) => Reaccion::con(&CLARO, &[Emocion::Sol, Emocion::Verano]),
            Self::Letra(true) => Reaccion::con(&LETRA_MAYOR, &[Emocion::Lectura]),
            Self::Letra(false) => Reaccion::con(&LETRA_MENOR, &[Emocion::Misterio]),
            Self::Tranquilo(_) => Reaccion::con(&SIN_CALMA, &[Emocion::Animo, Emocion::Mar]),
            Self::Suelta(que) => Reaccion::con(
                match que {
                    Arrastrado::Torrent => &SUELTA_TORRENT,
                    Arrastrado::Varios => &SUELTA_VARIOS,
                    _ => &SUELTA,
                },
                &[Emocion::Atrapa],
            ),
            Self::SeVa => Reaccion::con(&SE_VA, &[Emocion::Escapa]),
        }
    }
}

/// Lo que espera su turno.
#[derive(Debug, Default)]
pub struct Cola {
    espera: Vec<(Suceso, f32)>,
    descanso: f32,
}

impl Cola {
    pub fn llega(&mut self, nuevo: Suceso) {
        if let Some(i) = self.espera.iter().position(|(o, _)| nuevo.deshace(o)) {
            self.espera.remove(i);
            return;
        }
        if let Suceso::Vuelve(despues) = &nuevo
            && let Some((Suceso::Vuelve(antes), lleva)) = self
                .espera
                .iter_mut()
                .find(|(otro, _)| matches!(otro, Suceso::Vuelve(_)))
        {
            antes.junta(despues.clone());
            *lleva = 0.0;
            return;
        }
        // De lo mismo, lo último.
        self.espera
            .retain(|(otro, _)| discriminant(otro) != discriminant(&nuevo));
        self.espera.push((nuevo, 0.0));
    }

    /// Se ha puesto en privado: lo que lleva el nombre de algo ya no se dice.
    pub fn sin_nombres(&mut self) {
        self.espera.retain(|(s, _)| !s.nombra());
    }

    /// Se la vuelve a ver: antes de decir nada, que se note que está.
    pub fn asentar(&mut self) {
        self.descanso = self.descanso.max(ASIENTA);
    }

    /// Acaba de decir algo suyo.
    pub fn descansar(&mut self) {
        self.descanso = DESCANSA;
    }

    pub fn descansa(&self) -> bool {
        self.descanso > 0.0
    }

    /// Pasan `dt` segundos en los que podría hablar.
    pub fn pasa(&mut self, dt: f32) {
        self.descanso = (self.descanso - dt).max(0.0);
    }

    /// Pasan `dt` segundos a la vista. Lo que ya no viene a cuento se olvida.
    pub fn envejece(&mut self, dt: f32) {
        for (_, lleva) in &mut self.espera {
            *lleva += dt;
        }
        self.espera.retain(|(_, lleva)| *lleva < CADUCA);
    }

    /// Lo que toca decir, si ya ha descansado.
    pub fn toca(&mut self) -> Option<Suceso> {
        if self.descansa() {
            return None;
        }
        let (i, _) = self
            .espera
            .iter()
            .enumerate()
            .max_by_key(|(i, (s, _))| (s.peso(), std::cmp::Reverse(*i)))?;
        let (suceso, _) = self.espera.remove(i);
        if suceso.saluda() {
            self.espera.retain(|(otro, _)| !otro.saluda());
        }
        Some(suceso)
    }

    /// ¿Tiene algo por contar?
    pub fn espera_algo(&self) -> bool {
        !self.espera.is_empty()
    }

    #[cfg(test)]
    pub fn esperan(&self) -> Vec<Suceso> {
        self.espera.iter().map(|(s, _)| s.clone()).collect()
    }
}

/// Cómo está lo que se nota sin que nadie lo cuente. La primera vez es la de partida: no es ninguna noticia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Foto {
    oscuro: bool,
    letra: Letra,
    idioma: Idioma,
    pub tranquilo: bool,
    sin_red: bool,
}

impl Foto {
    pub fn de(s: &State, oscuro: bool) -> Self {
        Self {
            oscuro,
            letra: s.apariencia.letra,
            idioma: undaload_idioma::actual(),
            tranquilo: s.tranquilo,
            sin_red: s.sin_red,
        }
    }

    /// Lo que ha cambiado desde `antes`.
    pub fn desde(self, antes: Self) -> Vec<Suceso> {
        let mut hay = vec![];
        if self.oscuro != antes.oscuro {
            hay.push(Suceso::Luz(self.oscuro));
        }
        let mide = |l: Letra| Letra::TODAS.iter().position(|otra| *otra == l);
        if self.letra != antes.letra {
            hay.push(Suceso::Letra(mide(self.letra) > mide(antes.letra)));
        }
        if self.idioma != antes.idioma {
            hay.push(Suceso::Idioma);
        }
        if self.tranquilo != antes.tranquilo {
            hay.push(Suceso::Tranquilo(self.tranquilo));
        }
        if self.sin_red != antes.sin_red {
            hay.push(Suceso::Red(!self.sin_red));
        }
        hay
    }
}

/// Lo que se enchufa. De cada cosa, lo que ya estaba la primera vez que se miró no cuenta.
#[derive(Debug, Default)]
pub struct Enchufes {
    discos: Option<Vec<PathBuf>>,
    suenan: Option<HashSet<String>>,
}

impl Enchufes {
    /// Los discos que hay ahora. `lectores`, cuáles son un Kindle o un Kobo.
    pub fn discos(&mut self, hay: Vec<PathBuf>, lectores: &[Aparato]) -> Option<Suceso> {
        let antes = self.discos.replace(hay.clone())?;
        let nuevo = hay.into_iter().find(|d| !antes.contains(d))?;
        let nombre = nuevo.file_name()?.to_string_lossy().into_owned();
        // Quien mira los discos cuenta antes los lectores: ya se sabe si lo es.
        Some(match lectores.iter().find(|a| a.raiz == nuevo) {
            Some(a) => Suceso::Lector(a.marca.nombre()),
            None => Suceso::Disco(nombre),
        })
    }

    /// Por dónde se puede oír ahora: su identificador y su nombre.
    pub fn suena(&mut self, hay: &[(String, String)]) -> Option<Suceso> {
        let ids = hay.iter().map(|(id, _)| id.clone()).collect();
        let antes = self.suenan.replace(ids)?;
        hay.iter()
            .any(|(id, nombre)| !antes.contains(id) && de_ponerse(nombre))
            .then_some(Suceso::Auriculares)
    }

    /// Ha dejado de escuchar: lo que se enchufe mientras no es noticia al volver.
    pub fn sordo(&mut self) {
        self.suenan = None;
    }
}

/// ¿Son de los que se ponen en las orejas? Un monitor o un altavoz también suenan.
fn de_ponerse(nombre: &str) -> bool {
    const SUYAS: [&str; 14] = [
        "airpods",
        "auricular",
        "cascos",
        "headphone",
        "headset",
        "earphone",
        "earbud",
        "earpods",
        "buds",
        "beats",
        "wh-1000",
        "wf-1000",
        "耳机",
        "耳塞",
    ];
    let nombre = formato::llano(nombre);
    SUYAS.iter().any(|p| nombre.contains(p))
}

/// ¿Se puede nombrar un archivo de la persona? Ni lo de adultos ni lo pedido en privado.
pub fn se_nombra(s: &State, descarga: &str, ruta: &Path) -> bool {
    !s.preferencias.privada
        && !crate::continuar::es_adulta(s, descarga, ruta)
        && !crate::fuera::se_pidio_en_privado(s, descarga)
}

// Lo que dice en cada caso. `{t}` es un nombre; `{n}`, una cantidad; `{a}` y `{b}`, lo que se ha hecho.
const DOS_COSAS: [&str; 2] = [
    "Entre {a} y {b}, no has parado",
    "¿Toca {a} y {b}? ¡Qué rato más completo!",
];
const MUCHAS_COSAS: [&str; 3] = [
    "¡No has parado! Siéntate un poco",
    "Me doy la vuelta y lo haces todo",
    "¡Vaya rato más aprovechado!",
];
const HAN_LLEGADO: [&str; 3] = [
    "¡{n} de golpe! Vaya redada",
    "Han llegado {n} mientras no miraba",
    "La red venía llena: {n}",
];
const HA_VISTO: [&str; 3] = [
    "¿Qué tal «{t}»?",
    "¿Te ha gustado «{t}»?",
    "«{t}»… ¡no me la destripes!",
];
const HA_VISTO_ALGO: [&str; 3] = [
    "¿Qué tal la sesión?",
    "¿Ha merecido la pena?",
    "¡No me cuentes el final!",
];
const HA_LEIDO: [&str; 3] = [
    "¿Cómo acaba «{t}»? ¡No me lo digas!",
    "¡Te has acabado «{t}»!",
    "«{t}», leído. ¿Y ahora?",
];
const HA_LEIDO_ALGO: [&str; 2] = ["¡Cuánto has leído!", "Qué bien se lee aquí, ¿eh?"];
const HA_TIRADO_UNA: [&str; 3] = [
    "Uno menos. ¡Qué ligereza!",
    "A la Papelera, y a otra cosa",
    "Adiós, adiós…",
];
const HA_TIRADO: [&str; 3] = [
    "¡{n} fuera! Ya se respira",
    "Menuda limpieza: {n} menos",
    "¡Barrido! {n} a la Papelera",
];
const HA_DESHECHO: [&str; 3] = [
    "Te lo has pensado mejor, ¿eh?",
    "Aquí no ha pasado nada",
    "Uf, por qué poco",
];
const HA_ORDENADO: [&str; 3] = [
    "¡Cada cosa en su sitio!",
    "Así da gusto bucear",
    "Qué bien colocado todo",
];
const HA_COMPARTIDO: [&str; 3] = [
    "¡Qué detalle, compartir!",
    "Otros mares te lo agradecen",
    "Lo que se comparte, crece",
];
const TRAS_FALLO: [&str; 3] = [
    "Antes me cerré de golpe. ¡Ya estoy!",
    "¡Uy! Qué manera de cerrarme",
    "Me he dado un golpe. Ya se me pasa",
];
const TRAS_ACTUALIZAR: [&str; 3] = [
    "¡Estreno versión! ¿Quieres verlo?",
    "¿Me notas algo nuevo?",
    "¡Mira lo que traigo de nuevo!",
];
/// Sin verse más que esto son muchos días.
const MUCHOS: i64 = 10;
const TRAS_MUCHOS: [&str; 6] = [
    "¡{n} días sin verte!",
    "¡Cuánto tiempo! ¿Dónde andabas?",
    "¡Has vuelto! Ya criaba algas",
    "Te he guardado el sitio",
    "He cambiado las toallas",
    "He regado las algas",
];
const TRAS_DIAS: [&str; 6] = [
    "¡{n} días sin verte!",
    "¡Cuánto tiempo! ¿Dónde andabas?",
    "¡Has vuelto! Ya criaba algas",
    "Te he guardado el sitio",
    "¡Cuánta arena se ha juntado!",
    "Todo sigue donde lo dejaste",
];
const UN_ANO: [&str; 2] = [
    "¡Un año juntos! ¿Tarta?",
    "Hoy hace un año que nadamos juntos",
];
const ANOS: [&str; 2] = ["¡{n} años juntos! ¿Tarta?", "{n} años ya nadando juntos"];
const CON_RED: [&str; 3] = [
    "¡Ya hay conexión! ¿Por dónde íbamos?",
    "¡Ha vuelto la red!",
    "Vuelve a correr el agua",
];
const SIN_RED: [&str; 3] = [
    "¿Y la conexión? Se ha ido",
    "Nos hemos quedado sin red",
    "Sin conexión. Lo que ya tienes, sí se ve",
];
const SERIE_ACABADA: [&str; 3] = [
    "Último capítulo de «{t}». ¿Y ahora qué?",
    "«{t}», terminada. Qué vacío…",
    "Ya no queda «{t}». ¿Un abrazo?",
];
const TERCERA: [&str; 3] = [
    "¡Tres películas seguidas!",
    "¿La tercera ya? Traigo palomitas",
    "Tres del tirón. ¡Qué aguante!",
];
const OBRAS: [&str; 2] = [
    "¡Más de {n} obras en tu Biblioteca!",
    "Ya pasas de {n} obras. ¡Menudo tesoro!",
];
const MADRUGADAS: [&str; 3] = [
    "Tercera madrugada seguida…",
    "¿Otra vez tan tarde? Descansa un poco",
    "Tres noches ya. ¿Te canto una nana?",
];
const LECTOR: [&str; 2] = [
    "¡Un {t}! ¿Qué libro le ponemos?",
    "Hola, {t}. ¿Traes hambre de libros?",
];
const DISCO: [&str; 3] = [
    "¡Anda, «{t}»! ¿Qué trae?",
    "Hay disco nuevo: «{t}»",
    "«{t}» acaba de llegar",
];
const AURICULARES: [&str; 3] = [
    "¡Auriculares! ¿Qué oímos?",
    "Déjame uno a mí",
    "Ahora sí que se oye el mar",
];
const IDIOMA: [&str; 2] = ["¡Hola! Ahora hablo así", "¿Qué tal se me da este idioma?"];
const OSCURO: [&str; 3] = [
    "Uy, se ha hecho de noche",
    "Así brillo más",
    "Ya se ven las estrellas",
];
const CLARO: [&str; 3] = [
    "¡Buenos días otra vez!",
    "¡Cuánta luz! Voy a por las gafas",
    "Qué bien entra el sol",
];
const LETRA_MAYOR: [&str; 2] = ["¡Así se lee de lejos!", "Letras bien grandes. ¡Me gusta!"];
const LETRA_MENOR: [&str; 2] = ["Qué letra más chiquitita", "Voy a necesitar la lupa"];
const SIN_CALMA: [&str; 2] = ["¡A nadar otra vez!", "¡Se acabó la siesta!"];
const SUELTA: [&str; 3] = ["¡Lo tengo!", "¡Al agua!", "¡Buen lanzamiento!"];
const SUELTA_TORRENT: [&str; 2] = ["¡Al agua! Voy a por ello", "¡Ñam! Esto se baja"];
const SUELTA_VARIOS: [&str; 2] = ["¡De uno en uno, que me ahogo!", "¡Cuántas cosas!"];
const SE_VA: [&str; 3] = ["¿Al final no?", "Otra vez será", "Me había hecho ilusiones"];

/// Todas, para comprobar que están en cada idioma.
#[cfg(test)]
pub const TODAS: [&[&str]; 36] = [
    &DOS_COSAS,
    &MUCHAS_COSAS,
    &HAN_LLEGADO,
    &HA_VISTO,
    &HA_VISTO_ALGO,
    &HA_LEIDO,
    &HA_LEIDO_ALGO,
    &HA_TIRADO_UNA,
    &HA_TIRADO,
    &HA_DESHECHO,
    &HA_ORDENADO,
    &HA_COMPARTIDO,
    &TRAS_FALLO,
    &TRAS_ACTUALIZAR,
    &TRAS_DIAS,
    &UN_ANO,
    &ANOS,
    &CON_RED,
    &SIN_RED,
    &SERIE_ACABADA,
    &TERCERA,
    &OBRAS,
    &MADRUGADAS,
    &LECTOR,
    &DISCO,
    &AURICULARES,
    &IDIOMA,
    &OSCURO,
    &CLARO,
    &LETRA_MAYOR,
    &LETRA_MENOR,
    &SIN_CALMA,
    &SUELTA,
    &SUELTA_TORRENT,
    &SUELTA_VARIOS,
    &SE_VA,
];
