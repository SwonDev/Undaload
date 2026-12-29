//! Ver una carpeta y bajar un archivo por SFTP. Del cifrado y de saber con quién se habla se ocupa el `ssh` de macOS; aquí
//! va lo que se dice por dentro (draft-ietf-secsh-filexfer-02, que es la versión 3 y la que hablan todos).
//!
//! `ssh` no sale a la red: se le da hecha la conexión, al equipo que se ha comprobado y por la misma red que lo demás. No es solo
//! que no se le pida: va encerrado y macOS no le deja. Ni lee la configuración de la persona ni usa sus claves ni su lista de
//! equipos conocidos: la de la app va aparte.

use std::collections::VecDeque;
use std::process::Stdio;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, BufReader};
use tokio::net::{TcpStream, UnixListener};
use tokio::process::{Child, Command};
use tokio::task::JoinSet;

use super::ftp::{Destino, EnFtp, MAX_COSAS, SinLista, conectar, nombre_sano, pasajero};
use super::*;
use crate::escaneo_local::{CarpetaTemporal, TEMPORAL_DE_RATO};
use undaload_sistema::caja::{Caja, Permisos};

pub(super) const PIDE_USUARIO: &str = "Ese servidor pide usuario y contraseña. Van en el enlace: sftp://usuario:contraseña@servidor/archivo";
/// Con quién se ha hablado ya, como lo apunta `ssh`.
pub(super) const CONOCIDOS: &str = "sftp-conocidos";
/// La lista que ve `ssh`, en su carpeta: de los que conoce la app, solo el suyo.
const LISTA: &str = "k";

const VERSION: u32 = 3;
/// Más no es un paquete: es que no habla esto.
const MAX_PAQUETE: usize = 1024 * 1024;
/// Lo que admiten todos en una petición, y cuántas se dejan en camino: con una sola, a un servidor de lejos se le esperaría
/// más de lo que se le lee.
const TROZO: u32 = 32 * 1024;
const EN_CAMINO: usize = 32;
/// Lo que cabe entre quien lee del servidor y quien escribe en el disco.
const ENTREMEDIAS: usize = 1024 * 1024;

const EMPEZAR: u8 = 1;
const HOLA: u8 = 2;
const ABRIR: u8 = 3;
const CERRAR: u8 = 4;
const LEER: u8 = 5;
const ABRIR_CARPETA: u8 = 11;
const LEER_CARPETA: u8 = 12;
const COMO_ES: u8 = 17;
const ESTADO: u8 = 101;
const ASA: u8 = 102;
const DATOS: u8 = 103;
const NOMBRES: u8 = 104;
const ATRIBUTOS: u8 = 105;

const SE_ACABA: u32 = 1;
const NO_ESTA: u32 = 2;
const NO_DEJA: u32 = 3;

type Fin<T> = std::result::Result<T, ErrorIntento>;

/// ¿Es de un servidor SFTP?
pub(super) fn es_sftp(url: &str) -> bool {
    url.get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("sftp://"))
}

fn no_se_entiende() -> ErrorIntento {
    ErrorIntento::FalloEspejo("el servidor no habla SFTP".to_owned())
}

/// Lo que lleva dentro un paquete, leído por orden. Nada si se acaba antes de tiempo.
struct Dentro<'a>(&'a [u8]);

impl<'a> Dentro<'a> {
    fn trozo(&mut self, cuanto: usize) -> Option<&'a [u8]> {
        let (suyo, resto) = self.0.split_at_checked(cuanto)?;
        self.0 = resto;
        Some(suyo)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.trozo(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.trozo(8)?.try_into().ok()?))
    }

    fn cadena(&mut self) -> Option<&'a [u8]> {
        let cuanto = self.u32()?;
        self.trozo(cuanto as usize)
    }

    fn atributos(&mut self) -> Option<Atributos> {
        let trae = self.u32()?;
        let mut a = Atributos::default();
        if trae & 1 != 0 {
            a.tamano = Some(self.u64()?);
        }
        if trae & 2 != 0 {
            self.trozo(8)?;
        }
        if trae & 4 != 0 {
            a.clase = Some(self.u32()? & 0o170_000);
        }
        if trae & 8 != 0 {
            self.u32()?;
            a.cambiado = Some(self.u32()?);
        }
        if trae & 0x8000_0000 != 0 {
            for _ in 0..self.u32()? {
                self.cadena()?;
                self.cadena()?;
            }
        }
        Some(a)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Atributos {
    tamano: Option<u64>,
    clase: Option<u32>,
    cambiado: Option<u32>,
}

impl Atributos {
    /// Nada si no es ni archivo ni carpeta: un enlace puede llevar a cualquier parte y no se sigue.
    fn es_carpeta(self) -> Option<bool> {
        match self.clase? {
            0o040_000 => Some(true),
            0o100_000 => Some(false),
            _ => None,
        }
    }
}

fn cadena(en: &mut Vec<u8>, que: &[u8]) {
    en.extend((que.len() as u32).to_be_bytes());
    en.extend(que);
}

fn con_cadena(que: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(que.len() + 4);
    cadena(&mut v, que);
    v
}

/// Lo que tiene que seguir en marcha mientras se habla. Al soltarlo, `ssh` se para.
struct EnMarcha {
    ssh: Child,
    _puentes: JoinSet<()>,
    sitio: CarpetaTemporal,
}

pub(super) struct Sftp {
    entra: Box<dyn AsyncWrite + Send + Unpin>,
    sale: BufReader<Box<dyn AsyncRead + Send + Unpin>>,
    ultima: u32,
    marcha: Option<EnMarcha>,
}

impl Sftp {
    fn sobre(
        entra: impl AsyncWrite + Send + Unpin + 'static,
        sale: impl AsyncRead + Send + Unpin + 'static,
    ) -> Self {
        Self {
            entra: Box::new(entra),
            sale: BufReader::new(Box::new(sale)),
            ultima: 0,
            marcha: None,
        }
    }

    async fn mandar(&mut self, tipo: u8, cuerpo: &[u8]) -> Fin<()> {
        let mut paquete = Vec::with_capacity(cuerpo.len() + 5);
        paquete.extend((cuerpo.len() as u32 + 1).to_be_bytes());
        paquete.push(tipo);
        paquete.extend(cuerpo);
        let escribir = async {
            self.entra.write_all(&paquete).await?;
            self.entra.flush().await
        };
        escribir
            .await
            .map_err(|_| pasajero("el servidor ha cortado la conexión"))
    }

    async fn llega(&mut self) -> Fin<(u8, Vec<u8>)> {
        let leer = async {
            let largo = self.sale.read_u32().await? as usize;
            if !(1..=MAX_PAQUETE).contains(&largo) {
                return Ok(None);
            }
            let tipo = self.sale.read_u8().await?;
            let mut cuerpo = vec![0; largo - 1];
            self.sale.read_exact(&mut cuerpo).await?;
            Ok::<_, std::io::Error>(Some((tipo, cuerpo)))
        };
        tokio::time::timeout(TIMEOUT_LECTURA, leer)
            .await
            .map_err(|_| pasajero("el servidor no contesta"))?
            .map_err(|_| pasajero("el servidor ha cortado la conexión"))?
            .ok_or_else(no_se_entiende)
    }

    async fn saludar(&mut self) -> Fin<()> {
        self.mandar(EMPEZAR, &VERSION.to_be_bytes()).await?;
        let (tipo, cuerpo) = self.llega().await?;
        let suya = Dentro(&cuerpo).u32();
        if tipo == HOLA && suya.is_some_and(|v| v >= VERSION) {
            Ok(())
        } else {
            Err(no_se_entiende())
        }
    }

    /// Manda una petición y dice su número.
    async fn pedir(&mut self, tipo: u8, cuerpo: &[u8]) -> Fin<u32> {
        self.ultima = self.ultima.wrapping_add(1);
        let mut todo = self.ultima.to_be_bytes().to_vec();
        todo.extend(cuerpo);
        self.mandar(tipo, &todo).await?;
        Ok(self.ultima)
    }

    /// Lo que contesta, con el número de a qué.
    async fn respuesta(&mut self) -> Fin<(u8, u32, Vec<u8>)> {
        let (tipo, mut cuerpo) = self.llega().await?;
        let a_cual = Dentro(&cuerpo).u32().ok_or_else(no_se_entiende)?;
        cuerpo.drain(..4);
        Ok((tipo, a_cual, cuerpo))
    }

    async fn orden(&mut self, tipo: u8, cuerpo: &[u8]) -> Fin<(u8, Vec<u8>)> {
        let mia = self.pedir(tipo, cuerpo).await?;
        let (tipo, a_cual, cuerpo) = self.respuesta().await?;
        if a_cual != mia {
            return Err(no_se_entiende());
        }
        Ok((tipo, cuerpo))
    }

    /// El asa de un archivo o de una carpeta que se abre.
    async fn asa(&mut self, tipo: u8, cuerpo: &[u8], no: &str) -> Fin<Vec<u8>> {
        let (tipo, cuerpo) = self.orden(tipo, cuerpo).await?;
        if tipo == ASA {
            let asa = Dentro(&cuerpo).cadena().ok_or_else(no_se_entiende)?;
            return Ok(asa.to_vec());
        }
        Err(no_quiere(tipo, &cuerpo, no))
    }

    async fn como_es(&mut self, ruta: &str) -> Fin<Atributos> {
        let (tipo, cuerpo) = self.orden(COMO_ES, &con_cadena(ruta.as_bytes())).await?;
        if tipo == ATRIBUTOS {
            return Dentro(&cuerpo).atributos().ok_or_else(no_se_entiende);
        }
        let no = "Ese archivo no está en el servidor o no deja descargarlo";
        Err(no_quiere(tipo, &cuerpo, no))
    }

    async fn listar(&mut self, ruta: &str) -> Fin<Vec<EnFtp>> {
        let no = "Esa carpeta no está en el servidor o no deja verla";
        let pide = con_cadena(ruta.as_bytes());
        let asa = con_cadena(&self.asa(ABRIR_CARPETA, &pide, no).await?);
        let mut hay = Vec::new();
        // También cuenta las veces: uno que mande siempre algo que no se enseña no acabaría nunca.
        for _ in 0..MAX_COSAS {
            if hay.len() >= MAX_COSAS {
                break;
            }
            let (tipo, cuerpo) = self.orden(LEER_CARPETA, &asa).await?;
            if tipo != NOMBRES {
                if tipo == ESTADO && Dentro(&cuerpo).u32() == Some(SE_ACABA) {
                    break;
                }
                return Err(no_quiere(tipo, &cuerpo, no));
            }
            let mut d = Dentro(&cuerpo);
            let cuantos = d.u32().ok_or_else(no_se_entiende)?;
            if cuantos == 0 {
                break;
            }
            for _ in 0..cuantos {
                let nombre = d.cadena().ok_or_else(no_se_entiende)?;
                let _como_en_ls = d.cadena().ok_or_else(no_se_entiende)?;
                let a = d.atributos().ok_or_else(no_se_entiende)?;
                // Con un nombre que no se puede leer no se podría pedir después.
                let nombre = std::str::from_utf8(nombre).ok().and_then(nombre_sano);
                if let (Some(nombre), Some(carpeta)) = (nombre, a.es_carpeta()) {
                    hay.push(EnFtp {
                        nombre,
                        carpeta,
                        tamano: a.tamano.filter(|_| !carpeta),
                    });
                }
            }
        }
        hay.truncate(MAX_COSAS);
        let _ = self.orden(CERRAR, &asa).await;
        Ok(hay)
    }

    async fn pedir_trozo(&mut self, asa: &[u8], desde: u64, largo: u32) -> Fin<u32> {
        let mut pide = asa.to_vec();
        pide.extend(desde.to_be_bytes());
        pide.extend(largo.to_be_bytes());
        self.pedir(LEER, &pide).await
    }

    /// Manda a `a` el archivo desde ese byte, por orden aunque el servidor conteste en otro. `asa`, como va en el paquete.
    async fn volcar(
        mut self,
        asa: Vec<u8>,
        desde: u64,
        total: Option<u64>,
        mut a: impl AsyncWrite + Unpin,
    ) -> Fin<()> {
        let mut siguiente = desde;
        let mut en_camino: VecDeque<(u32, u64, u32)> = VecDeque::new();
        let mut llegados: HashMap<u32, Option<Vec<u8>>> = HashMap::new();
        loop {
            while en_camino.len() < EN_CAMINO && total.is_none_or(|t| siguiente < t) {
                let n = self.pedir_trozo(&asa, siguiente, TROZO).await?;
                en_camino.push_back((n, siguiente, TROZO));
                siguiente += u64::from(TROZO);
            }
            let Some((n, donde, largo)) = en_camino.pop_front() else {
                break;
            };
            let datos = loop {
                if let Some(suyo) = llegados.remove(&n) {
                    break suyo;
                }
                let (tipo, a_cual, cuerpo) = self.respuesta().await?;
                // Lo que se guarda hasta su turno son respuestas a lo que se ha pedido, y una de cada: así no puede llenar la memoria.
                let esperada = a_cual == n || en_camino.iter().any(|(e, ..)| *e == a_cual);
                if !esperada || llegados.contains_key(&a_cual) {
                    return Err(no_se_entiende());
                }
                let suyo = match tipo {
                    DATOS => {
                        let datos = Dentro(&cuerpo).cadena().ok_or_else(no_se_entiende)?;
                        let caben = datos.len() <= TROZO as usize;
                        Some(caben.then(|| datos.to_vec()).ok_or_else(no_se_entiende)?)
                    }
                    ESTADO if Dentro(&cuerpo).u32() == Some(SE_ACABA) => None,
                    _ => return Err(pasajero("el servidor ha dejado de mandar el archivo")),
                };
                llegados.insert(a_cual, suyo);
            };
            let Some(datos) = datos.filter(|d| !d.is_empty()) else {
                break;
            };
            let hay = datos.len().min(largo as usize);
            // Quien lee se ha ido: la descarga se ha parado o ha fallado, y lo dice ella.
            if a.write_all(&datos[..hay]).await.is_err() {
                return Ok(());
            }
            let hay = hay as u32;
            if hay < largo && total.is_none_or(|t| donde + u64::from(hay) < t) {
                // Ha mandado menos de lo pedido: lo que falta va antes que lo demás.
                let (donde, largo) = (donde + u64::from(hay), largo - hay);
                let n = self.pedir_trozo(&asa, donde, largo).await?;
                en_camino.push_front((n, donde, largo));
            }
        }
        let _ = a.shutdown().await;
        let _ = self.orden(CERRAR, &asa).await;
        Ok(())
    }

    /// Por qué se ha ido `ssh`, que es quien sabe si la clave vale o si el servidor no es el de siempre.
    async fn por_que(&mut self, si_no: ErrorIntento) -> ErrorIntento {
        let Some(marcha) = &mut self.marcha else {
            return si_no;
        };
        let Some(error) = marcha.ssh.stderr.take() else {
            return si_no;
        };
        let mut dicho = Vec::new();
        let mut corto = error.take(8 * 1024);
        let leer = corto.read_to_end(&mut dicho);
        let _ = tokio::time::timeout(Duration::from_secs(2), leer).await;
        que_ha_dicho(&String::from_utf8_lossy(&dicho)).unwrap_or(si_no)
    }
}

/// Lo que ha contestado en vez de lo que se le pedía.
fn no_quiere(tipo: u8, cuerpo: &[u8], no: &str) -> ErrorIntento {
    match Dentro(cuerpo).u32().filter(|_| tipo == ESTADO) {
        Some(NO_ESTA | NO_DEJA) => ErrorIntento::Perdido(no.to_owned()),
        Some(codigo) => ErrorIntento::FalloEspejo(format!(
            "ese servidor no ha aceptado la descarga (ha contestado {codigo})"
        )),
        None => no_se_entiende(),
    }
}

/// Lo que cuenta `ssh` al irse, si es algo que se sepa decir.
fn que_ha_dicho(dicho: &str) -> Option<ErrorIntento> {
    if dicho.contains("HAS CHANGED") || dicho.contains("Host key verification failed") {
        return Some(ErrorIntento::NoRecuperable(
            conocidos::HA_CAMBIADO.to_owned(),
        ));
    }
    if dicho.contains("Permission denied") || dicho.contains("Too many authentication failures") {
        return Some(ErrorIntento::NoRecuperable(PIDE_USUARIO.to_owned()));
    }
    dicho
        .contains("subsystem request failed")
        .then(|| ErrorIntento::FalloEspejo("ese servidor no da archivos por SFTP".to_owned()))
}

/// Entre comillas para la configuración de `ssh`, donde «%» empieza otra cosa.
fn entre_comillas(ruta: &Path) -> String {
    format!("\"{}\"", ruta.to_string_lossy().replace('%', "%%"))
}

/// Con qué se enciende: sin nada de lo que tenga la persona en `~/.ssh`, ni siquiera mirando si está.
fn opciones(d: &Destino, conocidos: &Path, red: &Path) -> Vec<String> {
    vec![
        "NumberOfPasswordPrompts=1".to_owned(),
        "PreferredAuthentications=password,keyboard-interactive".to_owned(),
        "PubkeyAuthentication=no".to_owned(),
        // Sin esto miraría si están las de siempre, aunque no fuera a usarlas.
        "IdentityFile=none".to_owned(),
        "CertificateFile=none".to_owned(),
        "GSSAPIAuthentication=no".to_owned(),
        "IdentityAgent=none".to_owned(),
        "ControlPath=none".to_owned(),
        // La primera vez se apunta cómo es; desde ahí, tiene que ser el mismo.
        "StrictHostKeyChecking=accept-new".to_owned(),
        format!("UserKnownHostsFile={}", entre_comillas(conocidos)),
        "GlobalKnownHostsFile=/dev/null".to_owned(),
        format!("HostKeyAlias={}", conocidos::nombre(&d.servidor, d.puerto)),
        "UpdateHostKeys=no".to_owned(),
        "ServerAliveInterval=20".to_owned(),
        "LogLevel=ERROR".to_owned(),
        format!("ProxyCommand=/usr/bin/nc -U '{}'", red.display()),
    ]
}

/// Lo que va detrás de `ssh`.
fn palabras(d: &Destino, conocidos: &Path, red: &Path) -> Vec<String> {
    let mut todas: Vec<String> = ["-F", "/dev/null", "-T", "-x", "-a", "-s"]
        .map(str::to_owned)
        .into();
    for o in opciones(d, conocidos, red) {
        todas.extend(["-o".to_owned(), o]);
    }
    // El nombre de verdad va en `HostKeyAlias`: la conexión ya está hecha.
    todas.extend(["-l", &d.usuario, "--", "servidor", "sftp"].map(str::to_owned));
    todas
}

/// Apunta en la lista de la app con quién se ha hablado, si era la primera vez. Solo ese: lo demás que hubiera en la que escribe `ssh` no
/// cuenta, que un servidor que lo rompiera podría hacerse pasar por los demás.
fn recordar(escrita: &Path, conocidos: &Path, cual: &str) -> Fin<()> {
    if conocidos::huella(conocidos, cual).is_some() {
        return Ok(());
    }
    let suya = conocidos::huella(escrita, cual).ok_or_else(no_se_entiende)?;
    conocidos::apuntar(conocidos, cual, &suya)
        .map_err(|e| pasajero(crate::fallos::frase(e.as_ref())))
}

/// `ssh` en su caja, a falta de lo que se le diga. De la persona no ve nada: lee `sitio`, la carpeta de sus enchufes, escribe en
/// `lista`, que tiene que estar, y no habla por ningún otro sitio. Ni conectarse, ni preguntar un nombre. Lanza lo que lleva sus
/// enchufes y `pide`, y nada más.
fn en_su_caja(sitio: &Path, lista: &Path, pide: &Path) -> std::io::Result<Command> {
    let mut orden = Caja {
        programa: Path::new("/usr/bin/ssh"),
        lee: Some(sitio),
        escribe: Some(lista),
        puerto: None,
    }
    .orden_con(&Permisos {
        lanza: &[
            Path::new("/bin/sh"),
            // En lo que se convierte `sh`.
            Path::new("/bin/bash"),
            Path::new("/usr/bin/nc"),
            pide,
        ],
        enchufes_en: Some(sitio),
        ..Permisos::default()
    })?;
    orden.env("SHELL", "/bin/sh").env("LC_ALL", "C");
    let mut orden = Command::from(orden);
    orden.kill_on_drop(true);
    Ok(orden)
}

/// Enciende `ssh` sobre una conexión ya abierta. La clave no va ni en su orden ni en el disco: la pide por un enchufe que solo
/// puede abrir la persona.
fn encender(tcp: TcpStream, d: &Destino, conocidos: &Path) -> crate::Result<Sftp> {
    let sitio = CarpetaTemporal::para_enchufes(TEMPORAL_DE_RATO)?;
    // Con una letra: es para lo que hay sitio.
    let (red, clave, pide) = (
        sitio.ruta().join("r"),
        sitio.ruta().join("c"),
        sitio.ruta().join("p"),
    );
    let (de_red, de_clave) = (UnixListener::bind(&red)?, UnixListener::bind(&clave)?);
    std::fs::write(
        &pide,
        format!(
            "#!/bin/sh\nexec /usr/bin/nc -U '{}' </dev/null\n",
            clave.display()
        ),
    )?;
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&pide, std::fs::Permissions::from_mode(0o700))?;
    }
    let mut puentes = JoinSet::new();
    puentes.spawn(async move {
        let mut tcp = tcp;
        if let Ok((mut suyo, _)) = de_red.accept().await {
            let _ = tokio::io::copy_bidirectional(&mut tcp, &mut suyo).await;
        }
    });
    let suya = format!("{}\n", d.clave);
    puentes.spawn(async move {
        while let Ok((mut pregunta, _)) = de_clave.accept().await {
            let _ = pregunta.write_all(suya.as_bytes()).await;
            let _ = pregunta.shutdown().await;
        }
    });
    let lista = sitio.ruta().join(LISTA);
    let cual = conocidos::nombre(&d.servidor, d.puerto);
    let suyo = conocidos::huella(conocidos, &cual);
    let suyo = suyo.map_or_else(String::new, |h| format!("{cual} {h}\n"));
    std::fs::write(&lista, suyo)?;
    let mut ssh = en_su_caja(sitio.ruta(), &lista, &pide)?
        .args(palabras(d, &lista, &red))
        .env("SSH_ASKPASS", &pide)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (Some(entra), Some(sale)) = (ssh.stdin.take(), ssh.stdout.take()) else {
        return Err("el servidor no contesta".into());
    };
    let mut suyo = Sftp::sobre(entra, sale);
    suyo.marcha = Some(EnMarcha {
        ssh,
        _puentes: puentes,
        sitio,
    });
    Ok(suyo)
}

impl Directas {
    async fn sesion_sftp(&self, url: &str, mut d: Destino) -> Fin<(Sftp, Destino)> {
        let (donde, interfaz) = self.a_donde(url, &mut d).await?;
        if d.de_cualquiera {
            // Por SFTP no se entra sin decir quién es.
            return Err(ErrorIntento::NoRecuperable(PIDE_USUARIO.to_owned()));
        }
        let conocidos = self.inner.ruta_estado.with_file_name(CONOCIDOS);
        let mut fallo = pasajero("no se encuentra el servidor");
        for direccion in donde {
            let tcp = match conectar(direccion, interfaz.as_deref()).await {
                Ok(tcp) => tcp,
                Err(e) => {
                    fallo = pasajero(format!("error de conexión: {}", crate::fallos::causa(&e)));
                    continue;
                }
            };
            let mut s = encender(tcp, &d, &conocidos)
                .map_err(|e| pasajero(crate::fallos::frase(e.as_ref())))?;
            match s.saludar().await {
                Ok(()) => {
                    if let Some(marcha) = &s.marcha {
                        let cual = conocidos::nombre(&d.servidor, d.puerto);
                        recordar(&marcha.sitio.ruta().join(LISTA), &conocidos, &cual)?;
                    }
                    return Ok((s, d));
                }
                Err(e) => match s.por_que(e).await {
                    e @ ErrorIntento::Transitorio { .. } => fallo = e,
                    e => return Err(e),
                },
            }
        }
        Err(fallo)
    }

    /// Lo que hay en una carpeta de un servidor SFTP. `url` acaba en «/».
    ///
    /// # Errors
    /// Si pide usuario y contraseña, o lo que pase, dicho para la persona.
    pub async fn listar_sftp(&self, url: &str) -> std::result::Result<Vec<EnFtp>, SinLista> {
        let mirar = async {
            let d = Destino::de(url).map_err(ErrorIntento::NoRecuperable)?;
            let (mut s, d) = self.sesion_sftp(url, d).await?;
            s.listar(&d.ruta).await
        };
        self.lista_por_esta_red(mirar).await
    }

    /// Qué archivo hay en una dirección de SFTP, sin bajarlo.
    pub(super) async fn sondear_sftp(&self, url: &str) -> Result<Sondeo> {
        let mirar = async {
            let d = Destino::leer(url).map_err(ErrorIntento::NoRecuperable)?;
            let (mut s, d) = self.sesion_sftp(url, d).await?;
            let a = s.como_es(&d.ruta).await?;
            Ok(Sondeo::Archivo(Archivo {
                nombre: d.nombre(),
                tamano: a.tamano,
            }))
        };
        mirar
            .await
            .map_err(|e: ErrorIntento| e.into_motivo().into())
    }

    /// Baja un archivo entero, o lo que le falte si sigue siendo el mismo.
    pub(super) async fn bajar_por_sftp(&self, ctx: IntentoArchivo<'_>) -> Fin<()> {
        let d = Destino::leer(ctx.url_archivo).map_err(ErrorIntento::NoRecuperable)?;
        let (mut s, d) = self.sesion_sftp(ctx.url_archivo, d).await?;
        let a = s.como_es(&d.ruta).await?;
        let fecha = a.cambiado.map(|c| c.to_string());
        let (id, carpeta) = (ctx.id, ctx.carpeta);
        let sitio = self
            .preparar_sitio(ctx, d.nombre(), a.tamano, fecha)
            .await?;
        // Para leer, y sin decir nada más de él.
        let mut pide = con_cadena(d.ruta.as_bytes());
        pide.extend(1_u32.to_be_bytes());
        pide.extend(0_u32.to_be_bytes());
        let no = "Ese archivo no está en el servidor o no deja descargarlo";
        let asa = con_cadena(&s.asa(ABRIR, &pide, no).await?);
        let (mut llega, sale) = tokio::io::duplex(ENTREMEDIAS);
        let mut trae = JoinSet::new();
        trae.spawn(s.volcar(asa, sitio.desde, a.tamano, sale));
        let hecho = self.recibir(id, carpeta, &sitio, &mut llega).await?;
        drop(llega);
        if a.tamano.is_none_or(|t| hecho < t) {
            // Sin tamaño anunciado, lo único que dice si está entero es que no se haya cortado.
            if let Some(Ok(Err(e))) = trae.join_next().await {
                return Err(e);
            }
            if a.tamano.is_some() {
                return Err(pasajero(format!(
                    "la descarga se ha cortado antes de acabar ({hecho} bytes)"
                )));
            }
        }
        self.finalizar_descarga(id, carpeta, sitio.ruta_final, sitio.ruta_parcial, hecho)
            .await
    }
}

#[cfg(test)]
mod tests;
