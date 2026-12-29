//! Con un servidor de mentira en este Mac que hace lo que hace el de ClamAV: se corta, pide esperar o cambia de lista.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt as _;

use undaload_sources::red_privada::Via;

use super::*;
use crate::escaneo_local::EscaneoLocal;
use crate::por_tor::pruebas::{DeMentira, de_mentira};

/// Lo que hace con la siguiente petición de una lista.
#[derive(Clone, Copy)]
enum Hace {
    /// La da entera.
    Bien,
    /// Da esos bytes y corta.
    Corta(usize),
    /// Da esos bytes y se calla.
    Calla(usize),
    /// Contesta con ese número y, si acaso, cuánto hay que esperar.
    Dice(u16, Option<u64>),
}

#[derive(Default)]
struct Nube {
    listas: Mutex<HashMap<String, Vec<u8>>>,
    /// Lo que hará, por orden; después, todo bien.
    guion: Mutex<Vec<Hace>>,
    /// Qué se le ha pedido y desde dónde.
    pedidos: Mutex<Vec<(String, u64)>>,
    dados: Mutex<usize>,
}

impl Nube {
    fn abrir() -> (Arc<Self>, String) {
        let nube = Arc::new(Self::default());
        nube.publicar(1);
        let oye = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let donde = format!("http://{}", oye.local_addr().expect("dirección"));
        let suya = nube.clone();
        thread::spawn(move || {
            for cliente in oye.incoming().flatten() {
                let suya = suya.clone();
                thread::spawn(move || suya.atender(cliente));
            }
        });
        (nube, donde)
    }

    /// Una edición de las dos listas: cambia todo lo de dentro.
    fn publicar(&self, edicion: u8) {
        let lista = |cuanto: usize| (0..cuanto).map(|i| (i % 251) as u8 ^ edicion).collect();
        *self.listas.lock().unwrap() = HashMap::from([
            ("/daily.cvd".to_owned(), lista(300_000)),
            ("/main.cvd".to_owned(), lista(900_000)),
        ]);
    }

    fn hara(&self, guion: &[Hace]) {
        *self.guion.lock().unwrap() = guion.iter().rev().copied().collect();
    }

    fn pedidos(&self) -> Vec<(String, u64)> {
        std::mem::take(&mut *self.pedidos.lock().unwrap())
    }

    fn atender(&self, mut cliente: TcpStream) {
        let mut lineas = BufReader::new(cliente.try_clone().expect("socket")).lines();
        let primera = lineas.next().and_then(Result::ok).unwrap_or_default();
        let cabeceras: Vec<String> = lineas
            .map_while(Result::ok)
            .take_while(|l| !l.is_empty())
            .collect();
        let dice = |cual: &str| {
            cabeceras.iter().find_map(|l| {
                let (nombre, valor) = l.split_once(": ")?;
                nombre.eq_ignore_ascii_case(cual).then_some(valor)
            })
        };
        // Con su nombre, y no con el de Undaload: es quien baja la lista.
        assert!(dice("user-agent").is_some_and(|n| n.starts_with("ClamAV/")));
        let ruta = primera.split(' ').nth(1).unwrap_or_default().to_owned();
        let datos = self.listas.lock().unwrap().get(&ruta).cloned();
        // El de verdad mira antes el principio de la lista, con su versión.
        let principio = dice("range") == Some("bytes=0-511");
        let Some(datos) = datos.filter(|d| !principio || d.len() > 512) else {
            let _ = cliente.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n");
            return;
        };
        if principio {
            let _ = write!(
                cliente,
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-511/{}\r\nContent-Length: 512\r\n\r\n",
                datos.len()
            );
            let _ = cliente.write_all(&datos[..512]);
            return;
        }
        let suya = format!("\"{}\"", crate::hash::hexadecimal(&datos[..16]));
        let desde = dice("range")
            .filter(|_| dice("if-range") == Some(suya.as_str()))
            .and_then(|r| r.strip_prefix("bytes=")?.strip_suffix('-')?.parse().ok())
            .unwrap_or(0_usize);
        self.pedidos.lock().unwrap().push((ruta, desde as u64));
        let hace = self.guion.lock().unwrap().pop();
        if let Some(Hace::Dice(numero, espera)) = hace {
            let espera = espera.map_or(String::new(), |s| format!("Retry-After: {s}\r\n"));
            let _ = write!(
                cliente,
                "HTTP/1.1 {numero} No\r\n{espera}Content-Length: 2\r\n\r\nno"
            );
            return;
        }
        let (total, resto) = (datos.len(), &datos[desde..]);
        let trozo = if desde > 0 {
            format!(
                "206 Partial Content\r\nContent-Range: bytes {desde}-{}/{total}",
                total - 1
            )
        } else {
            "200 OK".to_owned()
        };
        let _ = write!(
            cliente,
            "HTTP/1.1 {trozo}\r\nETag: {suya}\r\nContent-Length: {}\r\n\r\n",
            resto.len()
        );
        let hasta = match hace {
            Some(Hace::Corta(n) | Hace::Calla(n)) => n.min(resto.len()),
            _ => resto.len(),
        };
        let _ = cliente.write_all(&resto[..hasta]);
        *self.dados.lock().unwrap() += hasta;
        if let Some(Hace::Calla(_)) = hace {
            thread::sleep(Duration::from_secs(20));
        }
    }
}

struct Banco {
    raiz: PathBuf,
    nube: Arc<Nube>,
    donde: String,
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.raiz);
    }
}

impl Banco {
    /// El `freshclam` de aquí baja con `curl`, como el de verdad con su biblioteca, y como él tira lo que se le corta.
    fn nuevo(nombre: &str) -> Self {
        let raiz =
            std::env::temp_dir().join(format!("undaload-lista-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raiz);
        fs::create_dir_all(raiz.join("bin")).expect("carpeta");
        for (que, guion) in [
            ("clamscan", "#!/bin/sh\nexit 0\n"),
            (
                "freshclam",
                "#!/bin/sh\nfor a; do case \"$a\" in --datadir=*) d=${a#*=};; --config-file=*) c=${a#*=};; esac; done\n\
                 m=$(sed -n 's/^DatabaseMirror //p' \"$c\")\n\
                 t=$(mktemp -d \"$d/tmp.XXXXXXXXXX\")\n\
                 for n in daily main; do\n\
                 [ -s \"$d/$n.cvd\" ] && [ ! -e \"$d/hay-otra\" ] && continue\n\
                 curl -sS -f -A 'ClamAV/1.5.5 (de mentira)' -o \"$t/$n.cvd\" \"$m/$n.cvd\" || exit 11\n\
                 mv \"$t/$n.cvd\" \"$d/$n.cvd\"\ndone\nrm -rf \"$t\"\n",
            ),
        ] {
            let ruta = raiz.join("bin").join(que);
            fs::write(&ruta, guion).expect("guion");
            fs::set_permissions(&ruta, fs::Permissions::from_mode(0o755)).expect("permiso");
        }
        let (nube, donde) = Nube::abrir();
        Self { raiz, nube, donde }
    }

    fn db(&self) -> PathBuf {
        self.raiz.join("db")
    }

    /// Como al abrir la app: no recuerda nada que no esté en el disco.
    fn abrir_la_app(&self) -> Firmas {
        let bin = self.raiz.join("bin");
        Firmas::con_binarios(
            self.db(),
            Some(bin.join("clamscan")),
            Some(bin.join("freshclam")),
        )
        .con_espejo(&self.donde)
    }

    fn esta_puesta(&self) {
        for (nombre, datos) in &*self.nube.listas.lock().unwrap() {
            let puesta = fs::read(self.db().join(&nombre[1..])).expect("lista");
            assert!(puesta == *datos, "{nombre} no es la publicada");
        }
        let sobra: Vec<_> = fs::read_dir(self.db())
            .expect("carpeta")
            .chain(fs::read_dir(self.db().join(paso::A_MEDIAS)).expect("a medias"))
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("tmp.") || n.ends_with(".de"))
            .collect();
        assert!(sobra.is_empty(), "queda {sobra:?}");
    }

    /// La lista que hay es de hace esos días, y desde entonces no se ha probado.
    fn pasan_dias(&self, cuantos: u64) {
        let entonces = SystemTime::now() - Duration::from_secs(cuantos * 86_400);
        for nombre in ["main.cvd", "daily.cvd", COMPROBADA, INTENTADA] {
            fs::File::options()
                .write(true)
                .open(self.db().join(nombre))
                .and_then(|a| a.set_modified(entonces))
                .expect("fecha");
        }
    }

    fn ya_ha_pasado(&self) {
        fs::write(self.db().join("espera"), "1 2").expect("espera");
    }
}

#[test]
fn si_se_corta_la_red_sigue_por_donde_iba() {
    let banco = Banco::nuevo("corte");
    banco.nube.hara(&[
        Hace::Corta(300_000),
        Hace::Corta(500_000),
        Hace::Corta(100_000),
    ]);
    let estado = banco.abrir_la_app().actualizar_bloqueante();
    assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
    banco.esta_puesta();
    assert_eq!(
        banco.nube.pedidos(),
        [
            ("/daily.cvd".to_owned(), 0),
            ("/main.cvd".to_owned(), 0),
            ("/main.cvd".to_owned(), 500_000),
            ("/main.cvd".to_owned(), 600_000),
        ]
    );
    assert_eq!(
        *banco.nube.dados.lock().unwrap(),
        1_200_000,
        "ni un byte dos veces"
    );
}

#[test]
fn si_se_cierra_la_app_a_medias_no_se_empieza_de_cero() {
    let banco = Banco::nuevo("cierre");
    banco
        .nube
        .hara(&[Hace::Corta(300_000), Hace::Calla(700_000)]);
    let estado = banco
        .abrir_la_app()
        .con_tiempo_max(Duration::from_millis(700))
        .actualizar_bloqueante();
    assert!(
        matches!(&estado, EstadoFirmas::Fallo(m) if m.contains("tarda demasiado")),
        "{estado:?}"
    );
    banco.nube.pedidos();
    let estado = banco.abrir_la_app().actualizar_bloqueante();
    assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
    banco.esta_puesta();
    assert_eq!(banco.nube.pedidos(), [("/main.cvd".to_owned(), 700_000)]);
}

#[test]
fn si_mientras_tanto_ha_salido_otra_lista_no_se_mezclan() {
    let banco = Banco::nuevo("otra");
    banco
        .nube
        .hara(&[Hace::Corta(300_000), Hace::Calla(700_000)]);
    let estado = banco
        .abrir_la_app()
        .con_tiempo_max(Duration::from_millis(700))
        .actualizar_bloqueante();
    assert!(matches!(estado, EstadoFirmas::Fallo(_)), "{estado:?}");
    banco.nube.publicar(9);
    fs::write(banco.db().join("hay-otra"), "").expect("aviso");
    let estado = banco.abrir_la_app().actualizar_bloqueante();
    assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
    banco.esta_puesta();
}

/// Lo que pasó de verdad el 27-12-2026: se cerró la app dos veces a medias y el servidor pidió seis horas.
#[test]
fn si_el_servidor_pide_esperar_no_se_le_llama_ni_al_abrir_otra_vez() {
    let banco = Banco::nuevo("espera");
    banco.nube.hara(&[
        Hace::Corta(300_000),
        Hace::Corta(400_000),
        Hace::Dice(429, Some(21_600)),
    ]);
    let antes = ahora_secs();
    let firmas = banco.abrir_la_app();
    let EstadoFirmas::Espera { hasta } = firmas.actualizar_bloqueante() else {
        panic!("{:?}", firmas.estado());
    };
    assert!(
        (antes + 21_600..=antes + 21_660).contains(&hasta),
        "{hasta}"
    );
    assert_eq!(banco.nube.pedidos().len(), 3);

    // Se cierra y se abre, se analiza, se pide a mano: nadie llama.
    let firmas = banco.abrir_la_app();
    assert_eq!(
        firmas.actualizar_bloqueante(),
        EstadoFirmas::Espera { hasta }
    );
    assert_eq!(firmas.rehacer_bloqueante(), EstadoFirmas::Espera { hasta });
    assert!(!firmas.asegurar_en_segundo_plano());
    let archivo = banco.raiz.join("nota.txt");
    fs::write(&archivo, "hola").expect("archivo");
    let visto = EscaneoLocal::nuevo()
        .con_firmas(&firmas)
        .escanear(&archivo)
        .expect("análisis");
    assert!(visto.parcial, "sin lista no se da por limpio");
    assert!(!visto.motores.contains(&"clamscan".to_owned()));
    let dicho = firmas.dicho_en_espera(hasta);
    assert!(dicho.contains("nada se da por limpio"), "{dicho}");
    assert_eq!(banco.nube.pedidos(), []);

    // Cuando pasa, sigue por donde iba.
    banco.ya_ha_pasado();
    let estado = banco.abrir_la_app().actualizar_bloqueante();
    assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
    banco.esta_puesta();
    assert_eq!(banco.nube.pedidos(), [("/main.cvd".to_owned(), 400_000)]);
}

#[test]
fn con_una_lista_vieja_se_sigue_analizando_y_se_dice_de_que_dia_es() {
    let banco = Banco::nuevo("vieja");
    let firmas = banco.abrir_la_app();
    assert!(matches!(
        firmas.actualizar_bloqueante(),
        EstadoFirmas::AlDia { .. }
    ));
    // Hace cinco días, y el servidor no quiere dar la nueva.
    banco.pasan_dias(5);
    fs::write(banco.db().join("hay-otra"), "").expect("aviso");
    let de_cuando = firmas.fecha().expect("lista");
    banco.nube.hara(&[Hace::Dice(429, Some(3_600))]);
    let firmas = banco.abrir_la_app();
    let estado = firmas.actualizar_bloqueante();
    let EstadoFirmas::Espera { hasta } = estado else {
        panic!("{estado:?}");
    };
    assert_eq!(firmas.fecha(), Some(de_cuando), "no se da por renovada");
    let dicho = firmas.dicho_en_espera(hasta);
    assert!(dicho.contains(&en_hora_local(de_cuando).0), "{dicho}");
    assert!(dicho.contains("se analiza con la lista del"), "{dicho}");
    let archivo = banco.raiz.join("nota.txt");
    fs::write(&archivo, "hola").expect("archivo");
    let visto = EscaneoLocal::nuevo()
        .con_firmas(&firmas)
        .con_guion()
        .escanear(&archivo)
        .expect("análisis");
    assert!(
        visto.motores.contains(&"clamscan".to_owned()),
        "{:?}",
        visto.notas
    );
}

#[test]
fn si_el_servidor_no_quiere_el_paso_la_vez_siguiente_va_sin_el() {
    let banco = Banco::nuevo("rechazo");
    banco.nube.hara(&[Hace::Dice(403, None)]);
    let firmas = banco.abrir_la_app();
    let ahora = ahora_secs();
    let EstadoFirmas::Espera { hasta } = firmas.actualizar_bloqueante() else {
        panic!("{:?}", firmas.estado());
    };
    assert!(hasta >= ahora + 86_400, "un día, como freshclam");
    banco.ya_ha_pasado();
    let estado = banco.abrir_la_app().actualizar_bloqueante();
    assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
    let conf = fs::read_to_string(banco.db().join("freshclam.conf")).expect("conf");
    assert!(
        conf.contains(&format!("DatabaseMirror {}\n", banco.donde)),
        "{conf}"
    );
}

#[test]
fn sin_red_se_dice_que_no_se_pudo_conectar() {
    let mut banco = Banco::nuevo("sin-red");
    // Un puerto que se acaba de cerrar: no contesta nadie.
    let libre = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr());
    banco.donde = format!("http://{}", libre.expect("puerto"));
    let estado = banco.abrir_la_app().actualizar_bloqueante();
    assert_eq!(
        estado,
        EstadoFirmas::Fallo("no ha llegado la lista de virus: no se pudo conectar".to_owned())
    );
    assert_eq!(
        espera::leer(&banco.db()),
        None,
        "eso no es pedir que se espere"
    );
}

/// Con la lista vieja, cada archivo analizado pide renovarla: si no se puede, no se prueba con todos.
#[test]
fn lo_que_no_sale_no_se_repite_con_cada_archivo() {
    let banco = Banco::nuevo("seguidas");
    banco.nube.hara(&[Hace::Dice(500, None)]);
    let firmas = banco.abrir_la_app();
    assert!(firmas.asegurar_en_segundo_plano());
    let desde = Instant::now();
    while firmas.estado() == EstadoFirmas::Descargando && desde.elapsed() < Duration::from_secs(10)
    {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(matches!(firmas.estado(), EstadoFirmas::Fallo(_)));
    assert!((0..20).all(|_| !firmas.asegurar_en_segundo_plano()));
    assert!(!banco.abrir_la_app().asegurar_en_segundo_plano());
    assert_eq!(banco.nube.pedidos().len(), 1);
}

/// Lo que se hace solo cada unas horas: no pide nada hasta que pasa un día, y dice si ha llegado otra lista.
#[test]
fn se_renueva_sola_una_vez_al_dia() {
    let banco = Banco::nuevo("sola");
    let firmas = banco.abrir_la_app();
    assert!(
        !firmas.renovar_si_toca(),
        "sin ninguna, la pone quien la instala"
    );
    assert!(banco.nube.pedidos().is_empty());
    firmas.actualizar_bloqueante();
    banco.nube.pedidos();
    assert!(firmas.llegada().is_some());
    assert!((0..5).all(|_| !firmas.renovar_si_toca()));
    assert!(banco.nube.pedidos().is_empty(), "aún no ha pasado un día");

    banco.pasan_dias(2);
    assert_eq!(firmas.llegada(), None, "la que hay es vieja");
    // No hay otra: se comprueba, y la que hay vuelve a valer otro día.
    assert!(!firmas.renovar_si_toca());
    assert!(firmas.llegada().is_some() && !firmas.necesita_actualizacion());

    banco.pasan_dias(2);
    let antes = firmas.fecha().expect("lista");
    // El disco cuenta por segundos cuándo cambia algo.
    thread::sleep(Duration::from_millis(1_100));
    banco.nube.publicar(2);
    fs::write(banco.db().join("hay-otra"), "").expect("aviso");
    assert!(firmas.renovar_si_toca());
    assert!(firmas.llegada().is_some_and(|l| l > antes));
    banco.esta_puesta();
    banco.nube.pedidos();
    assert!(!firmas.renovar_si_toca());
    assert!(banco.nube.pedidos().is_empty());
}

/// Una app con la búsqueda privada encendida, con un Tor de mentira que lleva a la misma nube.
struct Privada {
    firmas: Firmas,
    tor: DeMentira,
    relevo: Relevo,
}

fn en_privado(banco: &Banco) -> Privada {
    let puerto = banco.donde.rsplit(':').next().and_then(|p| p.parse().ok());
    let tor = de_mentira(puerto.expect("puerto"));
    let (relevo, con) = (Relevo::default(), EnPrivado::default());
    con.poner(Some((tor.tor.clone(), relevo.clone())));
    let firmas = banco
        .abrir_la_app()
        .con_privado(con)
        .con_espejo_de_tor("http://lista.onion");
    Privada {
        firmas,
        tor,
        relevo,
    }
}

#[test]
fn en_privado_va_por_tor_y_por_un_camino_suyo() {
    let banco = Banco::nuevo("privado");
    let p = en_privado(&banco);
    // Por la conexión normal no contestaría nadie.
    let firmas = p.firmas.con_espejo("http://127.0.0.1:9");
    fs::create_dir_all(banco.db()).expect("carpeta");
    // Que otra vez no quisiera el paso no vale para salir sin él.
    fs::write(banco.db().join(SIN_PASO), "").expect("sello");
    let estado = firmas.actualizar_bloqueante();
    assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
    banco.esta_puesta();
    let pedidos = p.tor.pedidos();
    assert!(!pedidos.is_empty());
    assert!(
        pedidos.iter().all(|x| x == "lista-de-virus lista.onion:80"),
        "{pedidos:?}"
    );
}

/// Que ClamAV no quiera a quien llega por Tor no deja sin lista, ni gasta la espera de la conexión normal.
#[test]
fn si_clamav_no_admite_tor_va_por_la_normal() {
    for numero in [403, 429, 503] {
        let banco = Banco::nuevo(&format!("sin-tor-{numero}"));
        let p = en_privado(&banco);
        banco.nube.hara(&[Hace::Dice(numero, None)]);
        let estado = p.firmas.actualizar_bloqueante();
        assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
        banco.esta_puesta();
        assert_eq!(espera::leer(&banco.db()), None, "{numero}");
        assert!(!banco.db().join(SIN_PASO).exists());
        assert!(no_admite_tor(&banco.db()));
        // La vez siguiente ya se sabe, y no se le vuelve a preguntar por Tor.
        let por_tor = p.tor.pedidos().len();
        banco.pasan_dias(2);
        fs::write(banco.db().join("hay-otra"), "").expect("aviso");
        assert!(matches!(
            p.firmas.actualizar_bloqueante(),
            EstadoFirmas::AlDia { .. }
        ));
        assert_eq!(p.tor.pedidos().len(), por_tor);
    }
}

#[test]
fn con_parar_y_esperar_no_va_por_la_normal() {
    let banco = Banco::nuevo("tor-espera");
    let p = en_privado(&banco);
    p.relevo.si_falla_seguir(false);
    banco.nube.hara(&[Hace::Dice(403, None)]);
    for _ in 0..2 {
        let estado = p.firmas.actualizar_bloqueante();
        assert!(matches!(estado, EstadoFirmas::Espera { .. }), "{estado:?}");
    }
    assert_eq!(banco.nube.pedidos().len(), 1, "solo la que se rechazó");
    assert_eq!(
        espera::leer(&banco.db()),
        None,
        "a la normal no se le ha dicho nada"
    );
}

/// Con Tor caído no sale nada hasta que se haya avisado; después, por la normal.
#[test]
fn con_tor_caido_se_sigue_cuando_ya_se_ha_avisado() {
    let banco = Banco::nuevo("tor-caido");
    let p = en_privado(&banco);
    for via in [Via::Avisando, Via::Esperando] {
        p.tor.via.send_replace(via);
        let estado = p.firmas.actualizar_bloqueante();
        assert!(matches!(estado, EstadoFirmas::Fallo(_)), "{estado:?}");
        assert!(
            !banco.db().join(INTENTADA).exists(),
            "en cuanto se pueda, se prueba"
        );
    }
    assert!(banco.nube.pedidos().is_empty());
    p.tor.via.send_replace(Via::Normal);
    let estado = p.firmas.actualizar_bloqueante();
    assert!(matches!(estado, EstadoFirmas::AlDia { .. }), "{estado:?}");
    assert!(p.tor.pedidos().is_empty());
}

#[test]
fn la_hora_lleva_el_dia_si_no_es_hoy() {
    let ahora = ahora_secs();
    let (hoy, _) = en_hora_local(ahora);
    let luego = ahora + 3 * 86_400;
    let (dia, hora) = en_hora_local(luego + 60);
    assert_ne!(hoy, dia);
    assert_eq!(
        hasta_cuando(ahora, luego),
        format!("ClamAV pide esperar hasta el {dia} a las {hora}")
    );
    let (_, hora) = en_hora_local(ahora + 60);
    // A las 23:59 ya es otro día, y también lo dice.
    let dicho = hasta_cuando(ahora, ahora);
    assert!(dicho.ends_with(&format!("las {hora}")), "{dicho}");
}

/// El `freshclam` de verdad, con una lista de verdad ya bajada, contra la nube de aquí: `UNDALOAD_CLAMAV` es la carpeta del
/// antivirus y `UNDALOAD_CVD` la de una lista. No llama a nadie de fuera.
#[test]
#[ignore = "necesita el ClamAV de verdad y una lista ya bajada"]
fn el_freshclam_de_verdad_sigue_por_donde_iba() {
    let de = |variable: &str| PathBuf::from(std::env::var_os(variable).expect("variable"));
    let (clamav, cvd) = (de("UNDALOAD_CLAMAV"), de("UNDALOAD_CVD"));
    let banco = Banco::nuevo("de-verdad");
    let suyas = || {
        fs::read_dir(&cvd)
            .expect("lista")
            .flatten()
            .filter_map(|e| {
                let nombre = e.file_name().into_string().ok()?;
                let vale = nombre.ends_with(".cvd") || nombre.ends_with(".sign");
                vale.then(|| (format!("/{nombre}"), fs::read(e.path()).expect("leer")))
            })
    };
    let main = banco.nube.listas.lock().unwrap()["/main.cvd"].clone();
    *banco.nube.listas.lock().unwrap() = [("/main.cvd".to_owned(), main)]
        .into_iter()
        .chain(suyas())
        .collect();
    banco.nube.hara(&[
        Hace::Corta(9_000_000),
        Hace::Bien,
        Hace::Bien,
        Hace::Dice(429, Some(7_200)),
    ]);
    let firmas = Firmas::con_binarios(
        banco.db(),
        Some(clamav.join("bin/clamscan")),
        Some(clamav.join("bin/freshclam")),
    )
    .con_espejo(&banco.donde);
    let estado = firmas.actualizar_bloqueante();
    println!("{estado:?}\n{:?}", banco.nube.pedidos());
    println!(
        "{}",
        fs::read_to_string(banco.db().join("freshclam.log")).unwrap_or_default()
    );
    let puesta = fs::read(banco.db().join("daily.cvd")).expect("la ha puesto");
    assert!(suyas().any(|(n, d)| n == "/daily.cvd" && d == puesta));
}
