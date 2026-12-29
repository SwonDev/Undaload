use super::*;

const MB: f64 = 1e6;

/// Una línea con su cola: lo que cabe de camino sale de las ventanas de quienes bajan por ella.
struct Simulada {
    /// Bytes por segundo, y lo que tarda en ir y volver sin cola, en segundos.
    da: f64,
    base: f64,
    /// Lo que cabe en la cola del router, en bytes.
    router: f64,
    /// Lo que cada una tiene de camino como mucho: su ventana, o lo que su servidor quiera.
    ventanas: Vec<f64>,
    servidor: f64,
    recibido: Vec<f64>,
    /// Lo que otro mete en la línea: a un ritmo fijo, o todo lo que quepa.
    otro: Otro,
    otro_lleva: f64,
    /// Lo que cada una tiene esperando a que se la lea, y lo que parece que tarda de más por eso, en segundos.
    sin_leer: usize,
    parece: f64,
    aqui: Vec<Cual>,
    ahora: Instant,
    control: Control,
}

#[derive(Clone, Copy, PartialEq)]
enum Otro {
    Nadie,
    /// Sube a tope: la cola es de la subida, y son estos segundos.
    Sube(f64),
    Fijo(f64),
    Todo,
}

fn cual(i: usize) -> Cual {
    let suyo = SocketAddr::from(([203, 0, 113, i as u8 + 1], 443));
    (SocketAddr::from(([192, 0, 2, 1], 50_000 + i as u16)), suyo)
}

impl Simulada {
    fn nueva(da: f64, base: f64, cuantas: usize) -> Self {
        Self {
            da,
            base,
            router: 600_000.0,
            ventanas: vec![ANCHA; cuantas],
            servidor: ANCHA,
            recibido: vec![0.0; cuantas],
            otro: Otro::Nadie,
            otro_lleva: 0.0,
            sin_leer: 0,
            parece: 0.0,
            aqui: (0..cuantas).map(cual).collect(),
            ahora: Instant::now(),
            control: Control::default(),
        }
    }

    /// Lo que tarda ahora en ir y volver, en segundos, y lo que recibe cada una por segundo.
    fn reparto(&self) -> (f64, Vec<f64>, f64) {
        let de_camino: Vec<f64> = self.ventanas.iter().map(|v| v.min(self.servidor)).collect();
        let nuestro: f64 = de_camino.iter().sum();
        let (ajeno, fijo) = match self.otro {
            Otro::Nadie | Otro::Sube(_) => (0.0, 0.0),
            Otro::Fijo(v) => (0.0, v),
            Otro::Todo => (ANCHA, 0.0),
        };
        let da = self.da - fijo;
        let sube = match self.otro {
            Otro::Sube(cola) => cola,
            _ => 0.0,
        };
        let (nuestro_entra, ajeno_entra) = {
            // Lo que no cabe se pierde, y cada uno se queda con su parte.
            let cabe = da * (self.base + sube) + self.router;
            let parte = (cabe / (nuestro + ajeno)).min(1.0);
            (nuestro * parte, ajeno * parte)
        };
        let vuelta = ((nuestro_entra + ajeno_entra) / da).max(self.base + sube);
        let parte = nuestro_entra / nuestro;
        let cada = de_camino.iter().map(|v| v * parte / vuelta).collect();
        (vuelta, cada, ajeno_entra / vuelta + fijo)
    }

    /// Deja pasar esos segundos. Devuelve los bytes por segundo de todas y los milisegundos de cola, de media.
    fn pasan(&mut self, segundos: f64) -> (f64, f64) {
        let vueltas = (segundos / CADA.as_secs_f64()).round() as u32;
        let (mut bytes, mut cola) = (0.0, 0.0);
        for _ in 0..vueltas {
            let (tarda, cada, ajeno) = self.reparto();
            self.ahora += CADA;
            let miradas: Vec<Mirada> = cada
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    self.recibido[i] += v * CADA.as_secs_f64();
                    bytes += v * CADA.as_secs_f64();
                    Mirada {
                        cual: self.aqui[i],
                        retardo: ((tarda + self.parece) * 1_000.0) as u32,
                        al_enviar: (self.base * 1_000.0) as u32,
                        recibido: self.recibido[i] as u64,
                        sin_leer: self.sin_leer,
                    }
                })
                .collect();
            self.otro_lleva += ajeno * CADA.as_secs_f64();
            cola += (tarda - self.base) * 1_000.0;
            for (cual, ventana) in self.control.vuelta(self.ahora, &miradas) {
                let i = self.aqui.iter().position(|c| *c == cual).expect("suya");
                self.ventanas[i] = f64::from(ventana);
            }
        }
        (bytes / segundos, cola / f64::from(vueltas))
    }

    fn cierra(&mut self, i: usize) {
        self.aqui.remove(i);
        self.ventanas.remove(i);
        self.recibido.remove(i);
    }
}

#[test]
fn con_la_linea_libre_baja_lo_mismo_y_no_deja_cola() {
    for (da, base) in [(2.5 * MB, 0.02), (6.0 * MB, 0.08), (12.5 * MB, 0.04)] {
        for cuantas in [1, 4, 8] {
            let mut l = Simulada::nueva(da, base, cuantas);
            let (_, antes, _) = l.reparto();
            assert!(antes.iter().sum::<f64>() > da * 0.99);
            l.pasan(5.0);
            let (va, cola) = l.pasan(120.0);
            assert!(va > da * 0.99, "{cuantas} a {da}: {va}");
            assert!((20.0..60.0).contains(&cola), "{cuantas} a {da}: {cola} ms");
            assert_eq!(l.control.respiro(), Respiro::SinCola);
        }
    }
}

#[test]
fn si_otro_la_usa_se_aparta_y_vuelve_sola_al_acabar() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 4);
    l.pasan(20.0);
    l.otro = Otro::Todo;
    l.pasan(8.0);
    assert_eq!(l.control.respiro(), Respiro::DejaSitio);
    l.otro_lleva = 0.0;
    let (va, _) = l.pasan(60.0);
    assert!(l.otro_lleva / 60.0 > 1.1 * MB, "el otro: {}", l.otro_lleva);
    assert!(va > 2.5 * MB * 0.4, "sin pararse: {va}");
    l.otro = Otro::Nadie;
    l.pasan(6.0);
    let (va, _) = l.pasan(20.0);
    assert!(va > 2.5 * MB * 0.97, "de vuelta: {va}");
    assert_eq!(l.control.respiro(), Respiro::SinCola);
}

/// La cola de la subida se ve igual, pero apartarse no le serviría a nadie.
#[test]
fn si_otro_sube_a_tope_se_sigue_bajando_a_tope() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 4);
    l.pasan(20.0);
    l.otro = Otro::Sube(0.3);
    l.pasan(10.0);
    let (va, _) = l.pasan(300.0);
    assert!(va > 2.5 * MB * 0.9, "{va}");
    assert_ne!(l.control.respiro(), Respiro::DejaSitio);
    l.otro = Otro::Nadie;
    l.pasan(100.0);
    let (va, cola) = l.pasan(10.0);
    assert!(va > 2.5 * MB * 0.97 && cola < 60.0, "{va}, {cola} ms");
}

#[test]
fn a_quien_ve_un_directo_le_queda_su_parte_y_una_cola_corta() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 2);
    l.pasan(20.0);
    l.otro = Otro::Fijo(MB);
    l.pasan(8.0);
    let (va, cola) = l.pasan(30.0);
    assert!(va > 1.5 * MB * 0.97, "lo demás se aprovecha: {va}");
    assert!(cola < 60.0, "{cola} ms");
    assert_eq!(l.control.respiro(), Respiro::DejaSitio);
}

/// Con pérdidas, o si es el servidor el que no da más, no hay cola: no se toca nada.
#[test]
fn sin_cola_no_se_toca_ninguna() {
    let mut l = Simulada::nueva(12.5 * MB, 0.04, 3);
    l.servidor = 60_000.0;
    l.pasan(400.0);
    assert_eq!(l.ventanas, [ANCHA; 3]);
    assert_eq!(l.control.respiro(), Respiro::Libre);
}

/// Acaba una rápida y queda otra que nunca lo fue: no es que alguien use la línea.
#[test]
fn que_acabe_la_mas_rapida_no_es_dejar_sitio() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 2);
    l.pasan(10.0);
    l.ventanas[1] = 10_000.0;
    l.pasan(200.0);
    l.pasan(200.0);
    l.cierra(0);
    l.servidor = 20_000.0;
    l.pasan(20.0);
    assert_ne!(l.control.respiro(), Respiro::DejaSitio);
}

/// La web da de pronto mucho menos: sin cola, no es que haya alguien más.
#[test]
fn que_una_web_se_quede_sin_fuelle_no_es_dejar_sitio() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 4);
    l.pasan(20.0);
    l.servidor = 3_000.0;
    for _ in 0..40 {
        l.pasan(0.5);
        assert_ne!(l.control.respiro(), Respiro::DejaSitio);
    }
}

/// Con la cola a saltos también se nota que hay alguien.
#[test]
fn se_dice_que_se_deja_sitio_aunque_la_cola_vaya_a_saltos() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 4);
    l.pasan(20.0);
    let mut visto = false;
    for n in 0..60 {
        // Tres segundos con el directo tirando y uno sin él.
        l.otro = Otro::Fijo(if n % 4 == 3 { 0.6 * MB } else { 1.2 * MB });
        l.pasan(1.0);
        visto |= l.control.respiro() == Respiro::DejaSitio;
    }
    assert!(visto);
}

/// Al leer despacio parece que tarda más, pero la línea está libre: ni se frena ni se dice que la use alguien.
#[test]
fn con_un_limite_de_la_persona_no_se_toca_nada() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 4);
    l.pasan(20.0);
    // Se pone a mitad: a 1 MB/s entre las cuatro.
    (l.servidor, l.sin_leer, l.parece) = (5_000.0, 60_000, 0.3);
    l.control.limitada = true;
    let antes = l.ventanas.clone();
    for _ in 0..60 {
        l.pasan(1.0);
        assert_ne!(l.control.respiro(), Respiro::DejaSitio);
        assert_eq!(l.control.tope, None);
    }
    assert_eq!(l.ventanas, antes);
}

/// Al pasar a otra red más lejana, lo que ahora tarda no es cola.
#[test]
fn si_cambia_el_camino_se_vuelve_a_medir() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 2);
    l.pasan(30.0);
    l.base = 0.12;
    l.pasan(400.0);
    let (va, _) = l.pasan(60.0);
    assert!(va > 2.5 * MB * 0.97, "{va}");
}

#[test]
fn ed2k_se_frena_solo_si_baja_algo_mas_y_hay_cola() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 2);
    l.pasan(10.0);
    l.control.anotar_aparte(0);
    assert_eq!(l.control.tope_aparte, None);
    // Llena la línea, y su cola no la quitan las ventanas de los demás.
    l.otro = Otro::Todo;
    l.pasan(3.0);
    let mut va = 2.0 * MB;
    for _ in 0..8 {
        l.control.anotar_aparte(va as u64);
        va = l.control.tope_aparte.expect("tope");
        l.pasan(1.0);
    }
    let justo = 2.0 * MB * PARTE * 0.99..1.2 * MB;
    assert!(justo.contains(&va), "{va}");
    // Sin cola lo recupera poco a poco, y acaba sin tope.
    l.otro = Otro::Nadie;
    l.pasan(4.0);
    for _ in 0..60 {
        let tope = l.control.tope_aparte.unwrap_or(2.0 * MB);
        l.control.anotar_aparte(tope.min(2.0 * MB) as u64);
        l.pasan(1.0);
    }
    assert_eq!(l.control.tope_aparte, None);
    // Él solo no se frena: nadie aprovecharía lo que dejase.
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 2);
    l.otro = Otro::Todo;
    l.servidor = 1_000.0;
    l.pasan(10.0);
    l.control.anotar_aparte((2.0 * MB) as u64);
    assert_eq!(l.control.tope_aparte, None);
}

#[test]
fn al_acabar_las_estrechadas_recuperan_la_suya() {
    let mut l = Simulada::nueva(2.5 * MB, 0.02, 2);
    l.pasan(10.0);
    let mut sueltas = l.control.soltar();
    sueltas.sort();
    assert_eq!(sueltas, [cual(0), cual(1)]);
    assert!(l.control.conexiones.is_empty());
}

/// Con una conexión de verdad: macOS la cuenta, y la ventana se le cambia a ella y a ninguna otra.
#[test]
fn macos_cuenta_las_conexiones_y_deja_estrechar_la_suya() {
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("escucha");
    let una = std::net::TcpStream::connect(escucha.local_addr().expect("aquí")).expect("conectar");
    let _otra = escucha.accept().expect("aceptar");
    assert!(
        sistema::abiertas()
            .iter()
            .all(|a| !a.mirada.cual.1.ip().is_loopback()),
        "las de este Mac no pasan por la línea"
    );
    let suya = sistema::de_prueba(&una).expect("la cuenta");
    suya.poner_ventana(50_000);
    let puesta = || {
        socket2::SockRef::from(&una)
            .recv_buffer_size()
            .expect("ventana")
    };
    assert_eq!(puesta(), 50_000);
    // Si su número es ya de otra, no se toca.
    let ajena = sistema::Abierta {
        mirada: Mirada {
            cual: cual(9),
            ..suya.mirada
        },
        ..suya
    };
    ajena.poner_ventana(9_000);
    assert_eq!(puesta(), 50_000);
}
