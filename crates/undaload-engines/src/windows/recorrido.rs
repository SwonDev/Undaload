//! De lo bajado a jugar, paso a paso: mirar qué es, decir lo que no puede ser, prepararlo, instalarlo, abrirlo,
//! comprobar que arranca y, si no, cambiar una cosa y probar otra vez.
//!
//! Corre en su propio hilo y no decide nada que sea de la persona: lo pregunta por [`Quien`] y espera.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use undaload_sistema::caja_windows::{Pantalla, Red};

use super::comun::{self, Componente, Paquete};
use super::elegir::{self, Cual};
use super::fotos;
use super::intentos::{self, Cambio, Receta};
use super::lugar::Lugar;
use super::mast::Regla;
use super::probados::{self, Llego};
use super::protecciones::{self, Proteccion};
use super::que_es::{self, Imposible, Instalador, QueEs};
use super::{
    Causa, Como, Dictamen, Firmante, Juicio, Marcha, Motor, Reglas, Senales, Veredicto, juzgar,
};

/// Lo que decide la persona, y nadie por ella.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Duda {
    /// Abrir un programa que ha llegado de fuera, sabiendo quién lo firma.
    Firma {
        programa: String,
        firmante: Firmante,
    },
    /// Cuál de estos es el juego. Son rutas desde su disco.
    Cual(Vec<PathBuf>),
    /// Este solo puede ir a solas y sin conexión, sin su protección contra trampas.
    SinConexion,
    /// Poner algo de Microsoft, con su licencia.
    Poner(Componente),
    /// El instalador no puede sin Internet.
    InternetParaInstalar,
}

/// Lo que contesta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Respuesta {
    Si,
    No,
    /// El que ha elegido de [`Duda::Cual`].
    Este(usize),
}

/// Lo que se ha podido medir de un juego abierto. Lo que no, viene vacío.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Medidas {
    pub fotogramas: Option<f32>,
    /// La imagen está toda negra.
    pub negra: Option<bool>,
    /// No cambia nada de una foto a otra.
    pub quieta: Option<bool>,
    /// Ha dejado un informe de fallo.
    pub caida: bool,
    /// Con qué motor gráfico pinta, como lo llama Mast.
    pub grafico: Option<String>,
    /// Con qué versión de Mast.
    pub version: Option<String>,
}

/// Por dónde va.
#[derive(Clone, Debug, PartialEq)]
pub enum Paso {
    Mirando,
    Copiando,
    Analizando,
    Bajando(Componente),
    Poniendo(Componente),
    /// Con sus ventanas a la vista, o en silencio.
    Instalando {
        a_la_vista: bool,
    },
    /// Qué intento es y qué se ha cambiado.
    Abriendo {
        vez: usize,
        cambio: Option<Cambio>,
    },
    /// Ha arrancado. Si `pinta` es falso es que no se ha podido saber.
    Arranca {
        pinta: bool,
    },
    /// Lo que se ha medido con él abierto.
    Medido(Medidas),
    /// Ya está puesto: esto es lo que hay que recordar.
    Puesto(Puesto),
}

/// Lo que hay que recordar de un juego para abrirlo otra vez.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Puesto {
    /// El programa, desde su disco.
    pub programa: PathBuf,
    /// Cuándo se puso, en segundos Unix: lo de después son partidas.
    pub desde: u64,
    /// Con qué se abre.
    #[serde(default)]
    pub receta: Receta,
    /// La persona ha elegido abrirlo a solas y sin conexión.
    #[serde(default)]
    pub sin_conexion: bool,
    /// La última versión del motor con la que arrancó.
    #[serde(default)]
    pub version: Option<String>,
}

/// Por qué no puede ser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Motivo {
    /// De Windows de 16 bits o de DOS.
    DeAntes,
    Controlador,
    NoEsDeWindows,
    /// Dentro no hay ningún programa que abrir.
    SinPrograma,
    Proteccion(Option<&'static str>),
    Macos {
        pide: u32,
    },
    Memoria {
        pide: u32,
        hay: u32,
    },
    Sitio {
        hace_falta: u64,
        queda: u64,
    },
    /// Pide partes de Windows que el motor no tiene.
    Falta(Vec<String>),
    NoSeInstala,
    /// El análisis no lo da por bueno.
    Analisis(String),
    Otro(String),
}

/// Cómo acaba.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fin {
    /// No puede ser.
    Imposible(Motivo),
    /// Se ha probado todo y no va: con qué se abrió cada vez.
    NoHayManera { causa: Causa, probadas: Vec<Receta> },
    /// Se abrió y se ha cerrado.
    Cerrado { segundos: u64, caida: bool },
    /// Se probaba un cambio, y con él no arranca.
    ConEsoNo(Causa),
    /// La persona ha dicho que no, o lo ha dejado.
    Dejado,
}

/// Este Mac, para saber si puede.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EsteMac {
    pub macos: u32,
    /// En gigabytes.
    pub memoria: u32,
}

impl EsteMac {
    /// Este. Pregunta a macOS: fuera del hilo de la interfaz.
    #[must_use]
    pub fn este() -> Self {
        Self {
            macos: undaload_sistema::detectar_version().map_or(0, |v| v.mayor),
            memoria: crate::despierto::del_sistema::<u64>(c"hw.memsize")
                .and_then(|m| u32::try_from(m >> 30).ok())
                .unwrap_or(u32::MAX),
        }
    }
}

/// Lo que se quiere jugar.
#[derive(Clone, Debug)]
pub struct Pedido {
    pub titulo: String,
    /// Lo bajado.
    pub ruta: PathBuf,
    pub lugar: Lugar,
    pub plantilla: Lugar,
    pub mac: EsteMac,
    /// Si ya se puso otra vez.
    pub puesto: Option<Puesto>,
    /// Se abre para probar un cambio: con qué, y cuál es. No se guarda hasta que la persona diga que va mejor.
    pub probar: Option<(Receta, Cambio)>,
    /// La persona deja que se mire la ventana de este juego. Solo se mira con un cambio a prueba.
    pub fotos: bool,
    /// La persona ha dejado que este juego salga a Internet.
    pub internet: bool,
}

/// Lo que el recorrido no hace por sí mismo.
pub trait Quien {
    /// Pregunta y espera. Nada si lo ha dejado.
    fn preguntar(&self, duda: Duda) -> Option<Respuesta>;
    fn contar(&self, paso: Paso);
    /// Dónde está el programa que los abre. Si falta, lo pone con el sí de la persona. Nada si no quiere.
    ///
    /// # Errors
    /// Si no se puede poner.
    fn motor(&self) -> Result<Option<PathBuf>, String>;
    /// Una versión guardada de ese programa.
    fn motor_de(&self, version: &str) -> Option<PathBuf>;
    /// Pasa el análisis de siempre a una carpeta.
    ///
    /// # Errors
    /// Con lo que ha visto, si no la da por buena.
    fn analizar(&self, carpeta: &Path) -> Result<(), String>;
    /// Saca lo de un disco en una carpeta.
    ///
    /// # Errors
    /// Si no se puede abrir.
    fn sacar_disco(&self, imagen: &Path, destino: &Path) -> Result<(), String>;
    /// Baja un paquete de Microsoft.
    ///
    /// # Errors
    /// Si no se puede o no es el publicado.
    fn bajar(&self, paquete: &Paquete) -> Result<PathBuf, String>;
    /// La persona ha pedido cerrarlo o dejarlo.
    fn parar(&self) -> bool;
    /// Lo que queda en el disco.
    fn queda(&self) -> Option<u64>;
}

/// Cuántas cosas puede llevar dentro de otras: un ZIP con un disco con un instalador.
const HONDO: usize = 3;
/// Lo que se le deja a un instalador en silencio.
const CALLADO: Duration = Duration::from_secs(20 * 60);
/// Cada cuánto se mira cómo va.
const CADA: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 300 });
/// Cada cuánto se mide uno que está abierto, y cada cuánto se mira su imagen.
const MEDIR: Duration = Duration::from_millis(if cfg!(test) { 2 } else { 2_000 });
const MIRAR: Duration = Duration::from_millis(if cfg!(test) { 4 } else { 10_000 });

/// Lo que se puede decir de un juego sin tocarlo, para antes de bajarlo o de prepararlo.
#[must_use]
pub fn antes_de_nada(titulo: &str, ruta: Option<&Path>, mac: EsteMac) -> Option<Motivo> {
    if mac.macos < super::mast::MACOS {
        return Some(Motivo::Macos {
            pide: super::mast::MACOS,
        });
    }
    if let Some(p) = probados::de(titulo) {
        if p.llego == Llego::Proteccion {
            return Some(Motivo::Proteccion(None));
        }
        if let Some(pide) = p.memoria.filter(|pide| *pide > mac.memoria) {
            return Some(Motivo::Memoria {
                pide,
                hay: mac.memoria,
            });
        }
    }
    match que_es::mirar(ruta?) {
        QueEs::Imposible(i) => Some(imposible(i)),
        QueEs::Carpeta(c) => match protecciones::mirar(&c, titulo, &[]) {
            Proteccion::Imposible(cual) if probados::de(titulo).is_none() => {
                Some(Motivo::Proteccion(cual))
            }
            _ => None,
        },
        _ => None,
    }
}

fn imposible(i: Imposible) -> Motivo {
    match i {
        Imposible::DeAntes => Motivo::DeAntes,
        Imposible::Controlador => Motivo::Controlador,
    }
}

/// Lo que corta el recorrido antes de abrir nada.
enum Alto {
    No(Motivo),
    Dejado,
}

impl From<Box<dyn std::error::Error + Send + Sync>> for Alto {
    fn from(e: Box<dyn std::error::Error + Send + Sync>) -> Self {
        Self::No(Motivo::Otro(crate::fallos::en_frase(e)))
    }
}

impl From<std::io::Error> for Alto {
    fn from(e: std::io::Error) -> Self {
        Self::No(Motivo::Otro(crate::fallos::en_frase(e.into())))
    }
}

type Sigue<T> = Result<T, Alto>;

/// Lleva un juego de lo bajado a jugar. Vuelve cuando se cierra o cuando ya no hay nada que hacer.
pub fn recorrer(motor: &dyn Motor, quien: &dyn Quien, pedido: Pedido) -> Fin {
    let mut r = Recorrido {
        motor,
        quien,
        pedido,
        donde: PathBuf::new(),
        reglas: Vec::new(),
    };
    match r.preparar() {
        Err(Alto::No(motivo)) => Fin::Imposible(motivo),
        Err(Alto::Dejado) => Fin::Dejado,
        Ok(puesto) => r.jugar(puesto),
    }
}

struct Recorrido<'a> {
    motor: &'a dyn Motor,
    quien: &'a dyn Quien,
    pedido: Pedido,
    donde: PathBuf,
    reglas: Vec<Regla>,
}

impl Recorrido<'_> {
    fn si(&self, duda: Duda) -> Sigue<()> {
        match self.quien.preguntar(duda) {
            Some(Respuesta::Si) => Ok(()),
            _ => Err(Alto::Dejado),
        }
    }

    fn conseguir_motor(&mut self) -> Sigue<()> {
        self.donde = self
            .quien
            .motor()
            .map_err(|m| Alto::No(Motivo::Otro(m)))?
            .ok_or(Alto::Dejado)?;
        self.reglas = self.motor.reglas(&self.donde);
        Ok(())
    }

    fn preparar(&mut self) -> Sigue<Puesto> {
        self.quien.contar(Paso::Mirando);
        // Lo que ya se puso se abre sin volver a preguntar.
        if let Some(p) = self.pedido.puesto.clone()
            && self.pedido.lugar.disco().join(&p.programa).is_file()
        {
            self.conseguir_motor()?;
            return Ok(p);
        }
        let (titulo, mac) = (self.pedido.titulo.clone(), self.pedido.mac);
        if let Some(motivo) = antes_de_nada(&titulo, Some(&self.pedido.ruta), mac) {
            return Err(Alto::No(motivo));
        }
        if que_es::mirar(&self.pedido.ruta) == QueEs::Nada {
            return Err(Alto::No(Motivo::NoEsDeWindows));
        }
        self.que_quepa()?;
        self.conseguir_motor()?;

        // Lo de una vez que se quedó a medias.
        let lugar = self.pedido.lugar.clone();
        if lugar.raiz().exists() {
            std::fs::remove_dir_all(lugar.raiz())?;
        }
        lugar.crear()?;
        let fin = self.poner(&lugar);
        if fin.is_err() {
            // Sin acabar de poner no hay partidas que perder.
            let _ = std::fs::remove_dir_all(lugar.raiz());
        }
        fin
    }

    fn que_quepa(&self) -> Sigue<()> {
        let ocupa: u64 = if self.pedido.ruta.is_dir() {
            que_es::archivos(&self.pedido.ruta, 12)
                .iter()
                .filter_map(|r| r.metadata().ok())
                .map(|m| m.len())
                .sum()
        } else {
            self.pedido.ruta.metadata().map_or(0, |m| m.len())
        };
        // Lo copiado es un clon; lo que se saca o se instala, no, y suele ser el doble.
        let hace_falta = ocupa.saturating_mul(2) + (1 << 30);
        match self.quien.queda() {
            Some(queda) if queda < hace_falta => Err(Alto::No(Motivo::Sitio { hace_falta, queda })),
            _ => Ok(()),
        }
    }

    fn poner(&mut self, lugar: &Lugar) -> Sigue<Puesto> {
        self.quien.contar(Paso::Copiando);
        let mut origen = self.pedido.ruta.clone();
        let mut es = que_es::mirar(&origen);
        let suelto = lugar
            .suelto()
            .join(crate::directa::sanear_nombre(&self.pedido.titulo));
        for vuelta in 0.. {
            if vuelta > HONDO {
                return Err(Alto::No(Motivo::SinPrograma));
            }
            let nueva = lugar.raiz().join(format!("abierto-{vuelta}"));
            match &es {
                QueEs::Comprimido(c) => Lugar::sacar(c, &nueva)?,
                QueEs::Disco(d) => {
                    std::fs::create_dir_all(&nueva)?;
                    self.quien
                        .sacar_disco(d, &nueva)
                        .map_err(|m| Alto::No(Motivo::Otro(m)))?;
                }
                QueEs::Imposible(i) => return Err(Alto::No(imposible(*i))),
                QueEs::Nada => return Err(Alto::No(Motivo::SinPrograma)),
                QueEs::Programa(_) | QueEs::Instalador(_) | QueEs::Carpeta(_) => break,
            }
            origen = nueva;
            es = que_es::mirar(&origen);
        }
        let nuestra = origen.starts_with(lugar.raiz());
        let titulo = self.pedido.titulo.clone();
        let puesto = if let QueEs::Instalador(i) = &es {
            let sitio = lugar.instalador();
            // Los hay con los datos al lado: si vienen en una carpeta, va entera.
            let base = if origen.is_dir() {
                origen.clone()
            } else {
                i.ruta.clone()
            };
            llevar(&base, &sitio, nuestra)?;
            let suyo = if base.is_dir() {
                sitio.join(i.ruta.strip_prefix(&base).unwrap_or(&i.ruta))
            } else {
                sitio.join(i.ruta.file_name().unwrap_or_default())
            };
            self.revisar(&sitio)?;
            // Con las reglas del motor delante, lo que no puede ser se dice antes de instalar.
            let sin_conexion = self.proteccion(&sitio, &titulo)?;
            let suyo = Instalador {
                ruta: suyo,
                hecho: i.hecho,
            };
            self.firma(&suyo.ruta)?;
            let programa = self.instalar(lugar, &suyo)?;
            let _ = std::fs::remove_dir_all(&sitio);
            self.revisar(&lugar.disco())?;
            let carpeta = programa.parent().unwrap_or(&programa).to_owned();
            let sin_conexion = sin_conexion || self.proteccion(&carpeta, &titulo)?;
            (programa, sin_conexion)
        } else {
            let base = match &es {
                QueEs::Programa(p) => p.clone(),
                _ => origen.clone(),
            };
            llevar(&base, &suelto, nuestra)?;
            self.revisar(&suelto)?;
            let sin_conexion = self.proteccion(&suelto, &titulo)?;
            let programa = self.cual(lugar, elegir::elegir(&suelto, &titulo))?;
            self.firma(&programa)?;
            (programa, sin_conexion)
        };
        for vuelta in 0..=HONDO {
            let _ = std::fs::remove_dir_all(lugar.raiz().join(format!("abierto-{vuelta}")));
        }
        let (mut programa, sin_conexion) = puesto;
        if sin_conexion && let Some(suyo) = self.sin_su_proteccion(lugar) {
            programa = suyo;
        }
        // Lo que falte de Windows se sabe aquí: antes de abrirlo ninguna vez.
        let dictamen = self.dictamen(&programa)?;
        if let Veredicto::Falta(que) = dictamen.veredicto {
            return Err(Alto::No(Motivo::Falta(que)));
        }
        let mut receta = Receta::default();
        for c in dictamen.pide {
            if !c.paquetes().is_empty() {
                self.componente(c)?;
                receta.componentes.push(c);
            }
        }
        if !receta.componentes.is_empty() {
            lugar.poner_lo_comun(&self.pedido.plantilla)?;
        }
        let puesto = Puesto {
            programa: programa
                .strip_prefix(lugar.disco())
                .unwrap_or(&programa)
                .to_owned(),
            // Lo que se acaba de copiar no son partidas, y las marcas del disco tienen decimales.
            desde: ahora() + 1,
            receta,
            sin_conexion,
            version: None,
        };
        self.quien.contar(Paso::Puesto(puesto.clone()));
        Ok(puesto)
    }

    fn revisar(&self, carpeta: &Path) -> Sigue<()> {
        self.quien.contar(Paso::Analizando);
        self.quien
            .analizar(carpeta)
            .map_err(|m| Alto::No(Motivo::Analisis(m)))
    }

    /// Dice si solo va a solas, y la persona lo ha elegido.
    fn proteccion(&self, carpeta: &Path, titulo: &str) -> Sigue<bool> {
        match protecciones::mirar(carpeta, titulo, &self.reglas) {
            Proteccion::Ninguna => Ok(false),
            Proteccion::Imposible(cual) => Err(Alto::No(Motivo::Proteccion(cual))),
            Proteccion::SoloSinConexion => self.si(Duda::SinConexion).map(|()| true),
        }
    }

    /// El programa que es el juego, cuando el que se abre de siempre es el de su protección.
    fn sin_su_proteccion(&self, lugar: &Lugar) -> Option<PathBuf> {
        let disco = lugar.disco();
        let suyo = protecciones::regla(&disco, &self.pedido.titulo, &self.reglas)?
            .juego
            .as_deref()?
            .to_lowercase();
        que_es::archivos(&disco, 12).into_iter().find(|r| {
            r.to_string_lossy()
                .to_lowercase()
                .ends_with(&format!("/{suyo}"))
        })
    }

    fn dictamen(&self, programa: &Path) -> Sigue<Dictamen> {
        Ok(self.motor.comprobar(&self.donde, programa)?)
    }

    fn firma(&self, programa: &Path) -> Sigue<()> {
        let firmante = self.dictamen(programa)?.firmante;
        self.si(Duda::Firma {
            programa: super::limpio(&programa.file_name().unwrap_or_default().to_string_lossy()),
            firmante,
        })
    }

    fn cual(&self, lugar: &Lugar, cual: Cual) -> Sigue<PathBuf> {
        match cual {
            Cual::Este(r) => Ok(r),
            Cual::Ninguno => Err(Alto::No(Motivo::SinPrograma)),
            Cual::Pregunta(lista) => {
                let disco = lugar.disco();
                let cortas = lista
                    .iter()
                    .map(|r| r.strip_prefix(&disco).unwrap_or(r).to_owned())
                    .collect();
                match self.quien.preguntar(Duda::Cual(cortas)) {
                    Some(Respuesta::Este(i)) => lista.get(i).cloned().ok_or(Alto::Dejado),
                    _ => Err(Alto::Dejado),
                }
            }
        }
    }

    fn instalar(&self, lugar: &Lugar, cual: &Instalador) -> Sigue<PathBuf> {
        let mut red = Red::Cerrada;
        if let Some(callado) = cual.hecho.callado() {
            self.quien.contar(Paso::Instalando { a_la_vista: false });
            let como = Como {
                argumentos: callado.iter().map(|a| (*a).to_owned()).collect(),
                reglas: Reglas::Apagadas,
                pantalla: Pantalla::Cerrada,
                red,
                ..Como::default()
            };
            self.esperar_instalador(lugar, cual, &como, Some(CALLADO))?;
            match elegir::instalado(&lugar.disco(), &self.pedido.titulo) {
                Cual::Ninguno => {}
                hay => return self.cual(lugar, hay),
            }
        }
        // En silencio no ha podido, o no se sabe pedírselo: que lo siga la persona.
        loop {
            self.quien.contar(Paso::Instalando { a_la_vista: true });
            let como = Como {
                reglas: Reglas::Apagadas,
                red,
                ..Como::default()
            };
            self.esperar_instalador(lugar, cual, &como, None)?;
            match elegir::instalado(&lugar.disco(), &self.pedido.titulo) {
                Cual::Ninguno if red == Red::Cerrada => {
                    match self.quien.preguntar(Duda::InternetParaInstalar) {
                        Some(Respuesta::Si) => red = Red::Internet,
                        Some(_) => return Err(Alto::No(Motivo::NoSeInstala)),
                        None => return Err(Alto::Dejado),
                    }
                }
                Cual::Ninguno => return Err(Alto::No(Motivo::NoSeInstala)),
                hay => return self.cual(lugar, hay),
            }
        }
    }

    /// Espera a que acabe un instalador, y cierra lo que deje abierto.
    fn esperar_instalador(
        &self,
        lugar: &Lugar,
        cual: &Instalador,
        como: &Como,
        plazo: Option<Duration>,
    ) -> Sigue<()> {
        let mut marcha = self.motor.instalar(&self.donde, lugar, cual, como)?;
        let mut acabo: Option<Instant> = None;
        loop {
            let s = self.motor.verificar(lugar, &mut marcha);
            if !s.vivo || plazo.is_some_and(|p| marcha.desde.elapsed() >= p) {
                break;
            }
            // En silencio, lo que siga vivo cuando acaba es algo que ha dejado abierto.
            if s.salida.is_some() && plazo.is_some() {
                let desde = *acabo.get_or_insert_with(Instant::now);
                if desde.elapsed() >= Duration::from_secs(10) {
                    break;
                }
            }
            if self.quien.parar() {
                self.motor.parar(&mut marcha);
                return Err(Alto::Dejado);
            }
            std::thread::sleep(CADA);
        }
        self.motor.parar(&mut marcha);
        Ok(())
    }

    /// Pone algo de Microsoft en la plantilla, si no está.
    fn componente(&self, cual: Componente) -> Sigue<()> {
        if cual.puesto(&self.pedido.plantilla) {
            return Ok(());
        }
        self.si(Duda::Poner(cual))?;
        self.quien.contar(Paso::Bajando(cual));
        let mut bajados = Vec::new();
        for p in cual.paquetes() {
            bajados.push(self.quien.bajar(p).map_err(|m| Alto::No(Motivo::Otro(m)))?);
        }
        self.quien.contar(Paso::Poniendo(cual));
        comun::instalar(
            self.motor,
            &self.donde,
            &self.pedido.plantilla,
            cual,
            &bajados,
        )?;
        Ok(())
    }

    fn jugar(&self, puesto: Puesto) -> Fin {
        if let Some((receta, cambio)) = self.pedido.probar.clone() {
            return self.a_prueba(&puesto, &receta, cambio);
        }
        // La versión con la que iba, si ya no es la de ahora y se conserva.
        let iba_con = puesto
            .version
            .clone()
            .filter(|v| self.motor.version(&self.donde).as_ref() != Some(v))
            .filter(|v| self.quien.motor_de(v).is_some());
        let (mut receta, mut cambio) = (puesto.receta.clone(), None);
        let mut probadas = vec![receta.clone()];
        loop {
            self.quien.contar(Paso::Abriendo {
                vez: probadas.len(),
                cambio: cambio.clone(),
            });
            let causa = match self.una_vez(&puesto, &receta) {
                Ok(Una::Cerrado { segundos, caida }) => return Fin::Cerrado { segundos, caida },
                Ok(Una::Falla(c)) => c,
                Ok(Una::Parado) | Err(Alto::Dejado) => return Fin::Dejado,
                Err(Alto::No(m)) => return Fin::Imposible(m),
            };
            let toca = intentos::siguiente(&causa, &probadas, iba_con.as_deref());
            let Some((otra, que)) = toca else {
                return Fin::NoHayManera { causa, probadas };
            };
            if let Err(fin) = self.con_lo_que_pide(&que) {
                return fin;
            }
            probadas.push(otra.clone());
            (receta, cambio) = (otra, Some(que));
        }
    }

    /// Lo abre una vez con un cambio puesto, para que la persona diga cómo queda.
    fn a_prueba(&self, puesto: &Puesto, receta: &Receta, cambio: Cambio) -> Fin {
        if let Err(fin) = self.con_lo_que_pide(&cambio) {
            return fin;
        }
        self.quien.contar(Paso::Abriendo {
            vez: 1,
            cambio: Some(cambio),
        });
        let fin = self.una_vez(puesto, receta);
        // Las que haya hecho al cerrarse.
        let _ = std::fs::remove_dir_all(self.pedido.lugar.fotos());
        match fin {
            Ok(Una::Cerrado { segundos, caida }) => Fin::Cerrado { segundos, caida },
            Ok(Una::Falla(c)) => Fin::ConEsoNo(c),
            Ok(Una::Parado) | Err(Alto::Dejado) => Fin::Dejado,
            Err(Alto::No(m)) => Fin::Imposible(m),
        }
    }

    /// Si el cambio es poner algo de Microsoft, lo pone.
    fn con_lo_que_pide(&self, cambio: &Cambio) -> Result<(), Fin> {
        let Cambio::Poner(cual) = cambio else {
            return Ok(());
        };
        let puesto = self
            .componente(*cual)
            .and_then(|()| Ok(self.pedido.lugar.poner_lo_comun(&self.pedido.plantilla)?));
        puesto.map_err(|a| match a {
            Alto::Dejado => Fin::Dejado,
            Alto::No(m) => Fin::Imposible(m),
        })
    }

    fn medir(&self, s: &Senales, version: Option<&String>) -> Medidas {
        Medidas {
            fotogramas: s.fotogramas.map(f32::round),
            caida: s.caida,
            grafico: self.pedido.lugar.pinto_con(),
            version: version.cloned(),
            ..Medidas::default()
        }
    }

    fn una_vez(&self, puesto: &Puesto, receta: &Receta) -> Sigue<Una> {
        let lugar = &self.pedido.lugar;
        let programa = lugar.disco().join(&puesto.programa);
        let regla = protecciones::regla(&lugar.disco(), &self.pedido.titulo, &self.reglas);
        let sin_conexion = puesto.sin_conexion || regla.is_some_and(|r| r.sin_conexion);
        let fotos = self.pedido.fotos && self.pedido.probar.is_some();
        let como = Como {
            grafico: receta.grafico,
            ajustes: receta.ajustes.clone(),
            fotos,
            argumentos: regla
                .filter(|_| puesto.sin_conexion)
                .map(|r| r.argumentos.clone())
                .unwrap_or_default(),
            // Solo si la persona lo ha elegido para este juego vale abrirlo sin su protección.
            reglas: if sin_conexion && !puesto.sin_conexion {
                Reglas::Apagadas
            } else {
                Reglas::Valen
            },
            pantalla: Pantalla::Abierta,
            red: if self.pedido.internet && !sin_conexion {
                Red::Internet
            } else {
                Red::Cerrada
            },
        };
        // Un juego puede haberse quedado en una versión del motor. Si ya no se guarda, vale la de ahora.
        let donde = receta
            .version
            .as_deref()
            .and_then(|v| self.quien.motor_de(v))
            .unwrap_or_else(|| self.donde.clone());
        let version = self.motor.version(&donde);
        let mut marcha = self.motor.abrir(&donde, lugar, &programa, &como)?;
        let mut arranco = false;
        let mut medidas = Medidas::default();
        let (mut medido, mut mirado) = (Instant::now(), Instant::now());
        loop {
            let s = self.motor.verificar(lugar, &mut marcha);
            if arranco {
                if !s.vivo {
                    return Ok(cerrado(&marcha, &s));
                }
                if medido.elapsed() >= MEDIR {
                    medido = Instant::now();
                    let mut ahora = Medidas {
                        negra: medidas.negra,
                        quieta: medidas.quieta,
                        ..self.medir(&s, version.as_ref())
                    };
                    if fotos && mirado.elapsed() >= MIRAR {
                        let antes = self.motor.fotografiar(lugar, &mut marcha);
                        std::thread::sleep(CADA * 3);
                        let luego = self.motor.fotografiar(lugar, &mut marcha);
                        let visto = fotos::medir(&antes, &luego);
                        (ahora.negra, ahora.quieta) = (visto.negra, visto.quieta);
                        mirado = Instant::now();
                    }
                    if ahora != medidas {
                        medidas = ahora;
                        self.quien.contar(Paso::Medido(medidas.clone()));
                    }
                }
            } else {
                match juzgar(&s, marcha.desde.elapsed(), Instant::now()) {
                    Juicio::Esperar => {}
                    Juicio::Falla(causa) => {
                        self.motor.parar(&mut marcha);
                        return Ok(Una::Falla(causa));
                    }
                    bien => {
                        arranco = true;
                        mirado = Instant::now();
                        // Ya es su partida: cerrar la app no se la quita.
                        marcha.dejar_ir();
                        let pinta = bien == Juicio::Arranca;
                        self.quien.contar(Paso::Arranca { pinta });
                        // Lo que ha hecho que arranque se guarda para este juego. Lo que está a prueba, no todavía.
                        if self.pedido.probar.is_none() {
                            self.quien.contar(Paso::Puesto(Puesto {
                                receta: receta.clone(),
                                version: version.clone(),
                                ..puesto.clone()
                            }));
                        }
                    }
                }
            }
            if self.quien.parar() {
                self.motor.parar(&mut marcha);
                return Ok(if arranco {
                    Una::Cerrado {
                        segundos: marcha.desde.elapsed().as_secs(),
                        caida: false,
                    }
                } else {
                    Una::Parado
                });
            }
            std::thread::sleep(CADA);
        }
    }
}

/// Cómo acaba una vez.
enum Una {
    Cerrado { segundos: u64, caida: bool },
    Falla(Causa),
    Parado,
}

fn cerrado(marcha: &Marcha, s: &Senales) -> Una {
    Una::Cerrado {
        segundos: marcha.desde.elapsed().as_secs(),
        caida: s.caida,
    }
}

/// Lo nuestro se mueve; lo de la persona se clona.
fn llevar(de: &Path, a: &Path, nuestra: bool) -> crate::Result<()> {
    if nuestra && de.is_dir() {
        std::fs::create_dir_all(a.parent().unwrap_or(a))?;
        std::fs::rename(de, a)?;
        return Ok(());
    }
    Lugar::traer(de, a)
}

fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

#[cfg(test)]
mod tests;
