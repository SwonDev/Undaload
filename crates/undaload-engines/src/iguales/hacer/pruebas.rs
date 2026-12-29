//! Dos Mac con su carpeta cada uno, en este disco y sin red.

use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use super::*;
use crate::store::CarpetaIgual;

const ID: &str = "una";

struct Mac {
    nombre: &'static str,
    casa: PathBuf,
    base: Store,
    es: Igualador,
}

impl Drop for Mac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.casa);
    }
}

/// Lo que se escribe en una prueba no se ha escrito ahora mismo: si no, se esperaría a que acabara.
fn hace_un_rato(ruta: &Path, segundos: u64) {
    let cuando = SystemTime::now() - Duration::from_secs(segundos);
    let archivo = fs::File::options().write(true).open(ruta).unwrap();
    archivo.set_modified(cuando).unwrap();
}

impl Mac {
    fn nuevo(nombre: &'static str) -> Self {
        static CUANTOS: AtomicU32 = AtomicU32::new(0);
        let n = CUANTOS.fetch_add(1, Ordering::Relaxed);
        let casa = std::env::temp_dir().join(format!("iguales-{}-{n}", std::process::id()));
        fs::create_dir_all(casa.join("mia")).unwrap();
        let base = Store::en_memoria().unwrap();
        base.guardar_carpeta_igual(&CarpetaIgual {
            id: ID.into(),
            ruta: casa.join("mia"),
            aparatos: Vec::new(),
            dobles: Vec::new(),
            en_pausa: false,
        })
        .unwrap();
        let yo = Yo {
            aparato: nombre.into(),
            nombre: format!("Mac {nombre}"),
        };
        let es = Igualador::nuevo(base.clone(), ID.into(), &casa.join("mia"), yo).unwrap();
        disco::marcar(es.raiz(), ID).unwrap();
        Self {
            nombre,
            casa,
            base,
            es,
        }
    }

    fn ruta(&self, dentro: &str) -> PathBuf {
        self.es.raiz().ruta().join(dentro)
    }

    fn pone(&self, dentro: &str, que: &str, hace: u64) {
        let ruta = self.ruta(dentro);
        fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        fs::write(&ruta, que).unwrap();
        hace_un_rato(&ruta, hace);
    }

    fn lee(&self, dentro: &str) -> Option<String> {
        fs::read_to_string(self.ruta(dentro)).ok()
    }

    /// Todo lo que se ve en la carpeta, sin la de paso.
    fn hay(&self) -> Vec<String> {
        fn recorrer(en: &Path, raiz: &Path, hay: &mut Vec<String>) {
            for uno in fs::read_dir(en).unwrap().map(|u| u.unwrap()) {
                let ruta = uno.path();
                let dentro = ruta
                    .strip_prefix(raiz)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned();
                if dentro == disco::DE_PASO {
                    continue;
                }
                hay.push(dentro);
                if uno.file_type().unwrap().is_dir() {
                    recorrer(&ruta, raiz, hay);
                }
            }
        }
        let mut hay = Vec::new();
        recorrer(self.es.raiz().ruta(), self.es.raiz().ruta(), &mut hay);
        hay.sort();
        hay
    }

    fn sabe(&self) -> Vec<String> {
        let sabe = self.base.iguales_de_aqui(ID, "").unwrap().into_values();
        let corta = |c: &Cosa| {
            c.suma()
                .map_or_else(|| format!("{c:?}"), |s| s[..6].to_owned())
        };
        sabe.map(|a| {
            format!(
                "{}: {} {:?}",
                a.entrada.ruta,
                corta(&a.entrada.cosa),
                a.entrada.version
            )
        })
        .collect()
    }

    fn mira(&self) -> Mirada {
        self.es.mirar(&Donde::Todo, &|| true).unwrap()
    }

    /// Se entera de lo que ha hecho el otro.
    fn oye(&self, otro: &Self) {
        loop {
            let tengo = self.base.iguales_tengo_de(ID, otro.nombre).unwrap();
            let suyas = otro.base.iguales_para(ID, tengo).unwrap();
            if suyas.is_empty() {
                return;
            }
            self.base.iguales_llega_de(ID, otro.nombre, &suyas).unwrap();
        }
    }

    fn hace(&self, otro: &Self) -> Vec<Fin> {
        let tareas = self
            .es
            .quitar_enteras(self.es.por_hacer().unwrap())
            .unwrap();
        let mut fines = Vec::new();
        for t in &tareas {
            if let Some(baja) = t.trae.as_ref().filter(|b| !b.exists()) {
                fs::copy(otro.ruta(&t.entrada.ruta), baja).unwrap();
            }
            fines.push(self.es.hacer(t).unwrap());
        }
        fines
    }
}

/// Se hablan hasta que no queda nada que hacer, y tienen lo mismo.
fn juntar(a: &Mac, b: &Mac) {
    for _ in 0..8 {
        a.mira();
        b.mira();
        b.oye(a);
        a.oye(b);
        let hechas = a.hace(b).len() + b.hace(a).len();
        if hechas == 0 && !a.mira().hay && !b.mira().hay {
            assert_eq!(a.hay(), b.hay(), "\n{:#?}\n{:#?}", a.sabe(), b.sabe());
            for ruta in a.hay() {
                assert_eq!(
                    fs::read(a.ruta(&ruta)).ok(),
                    fs::read(b.ruta(&ruta)).ok(),
                    "{ruta}"
                );
            }
            return;
        }
    }
    panic!("no acaban nunca: {:?} y {:?}", a.hay(), b.hay());
}

fn dos() -> (Mac, Mac) {
    (Mac::nuevo("a"), Mac::nuevo("b"))
}

#[test]
fn lo_que_se_pone_se_cambia_y_se_quita_en_uno_pasa_al_otro() {
    let (a, b) = dos();
    a.pone("Informes/año.txt", "uno", 100);
    b.pone("suelto.txt", "de b", 100);
    fs::create_dir(a.ruta("Vacía")).unwrap();
    juntar(&a, &b);
    assert_eq!(b.lee("Informes/año.txt").as_deref(), Some("uno"));
    assert!(b.ruta("Vacía").is_dir());
    let fecha = |m: &Mac| {
        fs::metadata(m.ruta("suelto.txt"))
            .unwrap()
            .modified()
            .unwrap()
    };
    assert_eq!(fecha(&a), fecha(&b), "conserva la fecha");
    b.pone("Informes/año.txt", "dos", 50);
    juntar(&a, &b);
    assert_eq!(a.lee("Informes/año.txt").as_deref(), Some("dos"));
    fs::remove_file(a.ruta("suelto.txt")).unwrap();
    fs::remove_dir(a.ruta("Vacía")).unwrap();
    juntar(&a, &b);
    assert_eq!(b.hay(), ["Informes", "Informes/año.txt"]);
}

/// Lo que no se negocia.
#[test]
fn si_los_dos_cambian_lo_mismo_se_quedan_las_dos_versiones() {
    let (a, b) = dos();
    a.pone("Carta.txt", "antes", 1_000);
    juntar(&a, &b);
    a.pone("Carta.txt", "la de a", 60);
    b.pone("Carta.txt", "la de b, más larga", 30);
    juntar(&a, &b);
    let copia = "Carta (cambiado en Mac a).txt";
    assert_eq!(a.hay(), [copia, "Carta.txt"]);
    assert_eq!(b.lee("Carta.txt").as_deref(), Some("la de b, más larga"));
    assert_eq!(b.lee(copia).as_deref(), Some("la de a"));
    let dobles = |m: &Mac| m.base.carpeta_igual(ID).unwrap().unwrap().dobles;
    assert_eq!((dobles(&a), dobles(&b)), (vec![copia.to_owned()], vec![]));
    // Y la siguiente vez, otra.
    a.pone("Carta.txt", "otra de a", 20);
    b.pone("Carta.txt", "otra de b", 10);
    juntar(&a, &b);
    assert_eq!(a.hay().len(), 3);
}

#[test]
fn lo_que_uno_cambia_y_el_otro_quita_se_queda() {
    let (a, b) = dos();
    a.pone("x/Carta.txt", "antes", 1_000);
    juntar(&a, &b);
    fs::remove_dir_all(a.ruta("x")).unwrap();
    b.pone("x/Carta.txt", "sigo con ella", 30);
    juntar(&a, &b);
    assert_eq!(a.lee("x/Carta.txt").as_deref(), Some("sigo con ella"));
}

#[test]
fn al_empezar_con_dos_llenas_no_se_quita_nada() {
    let (a, b) = dos();
    a.pone("igual.txt", "lo mismo", 100);
    b.pone("igual.txt", "lo mismo", 900);
    a.pone("solo a.txt", "a", 100);
    b.pone("distinto.txt", "b", 100);
    a.pone("distinto.txt", "a", 200);
    juntar(&a, &b);
    assert_eq!(
        a.hay(),
        [
            "distinto (cambiado en Mac a).txt",
            "distinto.txt",
            "igual.txt",
            "solo a.txt"
        ]
    );
}

#[test]
fn cambiar_de_sitio_no_vuelve_a_traerlo_ni_lo_tira() {
    let (a, b) = dos();
    a.pone("Fotos/playa.jpg", "una foto", 100);
    a.pone("Fotos/monte.jpg", "otra foto", 100);
    juntar(&a, &b);
    fs::rename(a.ruta("Fotos"), a.ruta("Verano")).unwrap();
    a.mira();
    b.oye(&a);
    let tareas = b.es.por_hacer().unwrap();
    assert!(tareas.iter().all(|t| t.trae.is_none()), "ya las tiene");
    assert_eq!(b.es.se_quitan_muchos(&tareas).unwrap(), None);
    juntar(&a, &b);
    assert_eq!(b.hay(), ["Verano", "Verano/monte.jpg", "Verano/playa.jpg"]);
}

/// El disco se va y queda una carpeta vacía en su sitio.
#[test]
fn si_la_carpeta_no_es_la_que_se_eligio_no_se_da_nada_por_quitado() {
    let (a, b) = dos();
    a.pone("Carta.txt", "aquí", 100);
    juntar(&a, &b);
    fs::rename(a.ruta(""), a.casa.join("otro disco")).unwrap();
    fs::create_dir(a.casa.join("mia")).unwrap();
    assert!(!a.es.esta());
    assert!(a.es.mirar(&Donde::Todo, &|| true).is_err());
    b.oye(&a);
    assert!(b.es.por_hacer().unwrap().is_empty());
    // Vuelve, y todo sigue.
    fs::remove_dir(a.casa.join("mia")).unwrap();
    fs::rename(a.casa.join("otro disco"), a.casa.join("mia")).unwrap();
    juntar(&a, &b);
    assert_eq!(b.lee("Carta.txt").as_deref(), Some("aquí"));
}

#[test]
fn de_una_carpeta_que_no_se_puede_leer_no_se_deduce_nada() {
    let (a, b) = dos();
    a.pone("Cerrada/Carta.txt", "aquí", 100);
    juntar(&a, &b);
    let modo = |m: u32| fs::set_permissions(a.ruta("Cerrada"), fs::Permissions::from_mode(m));
    modo(0o000).unwrap();
    let mirada = a.mira();
    modo(0o755).unwrap();
    assert!(!mirada.hay);
}

/// Se guarda aquí justo entre que se mira y se pone lo del otro.
#[test]
fn lo_que_se_cambia_en_el_ultimo_instante_no_se_pisa() {
    let (a, b) = dos();
    a.pone("Carta.txt", "antes", 1_000);
    juntar(&a, &b);
    a.pone("Carta.txt", "de a", 60);
    a.mira();
    b.oye(&a);
    let tareas = b.es.por_hacer().unwrap();
    fs::copy(a.ruta("Carta.txt"), tareas[0].trae.as_ref().unwrap()).unwrap();
    b.pone("Carta.txt", "de b, sin que nadie lo haya visto", 5);
    assert_eq!(b.es.hacer(&tareas[0]).unwrap(), Fin::HaCambiado);
    assert_eq!(
        b.lee("Carta.txt").as_deref(),
        Some("de b, sin que nadie lo haya visto")
    );
    juntar(&a, &b);
    assert_eq!(a.hay().len(), 2, "las dos: {:?}", a.hay());
}

/// Lo que llega roto o a medias no se pone.
#[test]
fn lo_que_no_es_lo_que_decia_ser_no_se_pone() {
    let (a, b) = dos();
    a.pone("Carta.txt", "entera", 100);
    a.mira();
    b.oye(&a);
    let tareas = b.es.por_hacer().unwrap();
    fs::write(tareas[0].trae.as_ref().unwrap(), "ente").unwrap();
    assert_eq!(b.es.hacer(&tareas[0]).unwrap(), Fin::HaCambiado);
    assert!(b.hay().is_empty());
    juntar(&a, &b);
    assert_eq!(b.lee("Carta.txt").as_deref(), Some("entera"));
}

#[test]
fn lo_que_se_esta_escribiendo_espera() {
    let a = Mac::nuevo("a");
    fs::write(a.ruta("bajando.bin"), "a medias").unwrap();
    let mirada = a.mira();
    assert!(mirada.luego && !mirada.hay);
}

#[test]
fn vaciar_la_carpeta_en_uno_se_pregunta_y_se_puede_decir_que_no() {
    let (a, b) = dos();
    for n in 0..30 {
        a.pone(&format!("{n}.txt"), &format!("el {n}"), 100);
    }
    juntar(&a, &b);
    for n in 0..30 {
        fs::remove_file(a.ruta(&format!("{n}.txt"))).unwrap();
    }
    a.mira();
    b.oye(&a);
    let tareas = b.es.por_hacer().unwrap();
    assert_eq!(b.es.se_quitan_muchos(&tareas).unwrap(), Some((30, 30)));
    b.base.iguales_que_vuelvan(ID, "b", disco::ahora()).unwrap();
    juntar(&a, &b);
    assert_eq!(a.hay().len(), 30);
}

#[test]
fn una_carpeta_quitada_entera_va_junta_a_la_papelera_salvo_que_tenga_algo_mas() {
    let (a, b) = dos();
    for n in 0..5 {
        a.pone(&format!("Vieja/dentro/{n}.txt"), &format!("el {n}"), 100);
    }
    juntar(&a, &b);
    fs::remove_dir_all(a.ruta("Vieja")).unwrap();
    a.mira();
    b.oye(&a);
    let quedan = b.es.quitar_enteras(b.es.por_hacer().unwrap()).unwrap();
    assert!(quedan.is_empty() && b.hay().is_empty());
    // Con algo que aún no se ha visto, se queda eso.
    juntar(&a, &b);
    a.pone("Otra/1.txt", "uno", 100);
    a.pone("Otra/2.txt", "dos", 100);
    juntar(&a, &b);
    fs::remove_dir_all(a.ruta("Otra")).unwrap();
    a.mira();
    b.oye(&a);
    b.pone("Otra/nuevo.txt", "recién puesto", 10);
    juntar(&a, &b);
    assert_eq!(a.hay(), ["Otra", "Otra/nuevo.txt"]);
}

/// Lo que quita el otro Mac se devuelve desde la app, y al volver pasa otra vez al otro.
#[test]
fn lo_quitado_en_el_otro_mac_se_puede_devolver() {
    let (a, b) = dos();
    a.pone("suelto.txt", "uno", 100);
    a.pone("Vieja/1.txt", "dos", 100);
    a.pone("Vieja/2.txt", "tres", 100);
    juntar(&a, &b);
    fs::remove_file(a.ruta("suelto.txt")).unwrap();
    fs::remove_dir_all(a.ruta("Vieja")).unwrap();
    juntar(&a, &b);
    assert!(b.hay().is_empty());
    let apuntado = b.base.cambios_apuntados(diario::Estado::Hecho).unwrap();
    let mut de: Vec<_> = apuntado.iter().flat_map(|c| &c.pasos).collect();
    de.sort_by(|x, y| x.de.cmp(&y.de));
    let sitios: Vec<_> = de.iter().map(|p| p.de.clone()).collect();
    assert_eq!(sitios, [b.ruta("Vieja"), b.ruta("suelto.txt")]);
    for paso in de {
        paso.deshacer().unwrap().borrar();
    }
    assert_eq!(b.lee("suelto.txt").as_deref(), Some("uno"));
    juntar(&a, &b);
    assert_eq!(a.lee("Vieja/2.txt").as_deref(), Some("tres"));
}

/// Se cortó mientras cambiaba un archivo por otro: lo de antes se apunta con el sitio del que era.
#[test]
fn lo_que_dejo_un_corte_se_apunta_con_su_sitio() {
    let (a, b) = dos();
    a.pone("carta.txt", "primera", 100);
    juntar(&a, &b);
    let paso = disco::sitio_de_paso(b.es.raiz(), "0").unwrap();
    let ficha: String = {
        use sha2::Digest as _;
        let suma = sha2::Sha256::digest(b"carta.txt");
        suma.iter().take(12).map(|n| format!("{n:02x}")).collect()
    };
    fs::write(paso.with_file_name(format!("pone-{ficha}")), "la de antes").unwrap();
    soltar(&b.base, ID, b.es.raiz());
    let apuntado = b.base.cambios_apuntados(diario::Estado::Hecho).unwrap();
    assert_eq!(apuntado[0].pasos[0].de, b.ruta("carta.txt"));
    let guardado = fs::read_to_string(&apuntado[0].pasos[0].a).unwrap();
    assert_eq!(guardado, "la de antes");
}

/// La marca hace que macOS pregunte antes de abrirlo por primera vez. Que lleve o no la suya lo cuenta el otro Mac, y aquí
/// no basta con creerlo.
#[test]
fn lo_que_se_ejecuta_llega_marcado_diga_lo_que_diga_el_otro_mac() {
    let (a, b) = dos();
    for (ruta, modo) in [
        ("App.app/Contents/MacOS/uno", 0o755),
        ("guion", 0o755),
        ("orden.command", 0o644),
        ("carta.txt", 0o644),
    ] {
        a.pone(ruta, "contenido", 100);
        fs::set_permissions(a.ruta(ruta), fs::Permissions::from_mode(modo)).unwrap();
    }
    juntar(&a, &b);
    let sabido = b.base.iguales_de_aqui(ID, "").unwrap();
    assert!(
        sabido.values().all(|e| !e.entrada.marcado),
        "es lo que ha dicho"
    );
    let ver = crate::cuarentena::Cuarentena::nueva(PathBuf::new());
    let marcado = |ruta: &str| ver.marca(&b.ruta(ruta)).unwrap().is_some();
    for ruta in [
        "App.app",
        "App.app/Contents/MacOS/uno",
        "guion",
        "orden.command",
    ] {
        assert!(marcado(ruta), "{ruta}");
    }
    assert!(!marcado("carta.txt"));
    let modo = fs::metadata(b.ruta("guion")).unwrap().permissions().mode();
    assert_eq!(modo & 0o777, 0o755, "se sigue pudiendo ejecutar");
}

#[test]
fn lo_que_cuelga_de_enlaces_y_lo_suyo_de_cada_mac_no_pasa() {
    let (a, b) = dos();
    a.pone("App.app/Contents/A/uno", "programa", 100);
    fs::set_permissions(
        a.ruta("App.app/Contents/A/uno"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    symlink("A", a.ruta("App.app/Contents/Actual")).unwrap();
    symlink("/etc", a.ruta("fuera")).unwrap();
    a.pone(".DS_Store", "del Finder", 100);
    let mirada = a.mira();
    assert_eq!(
        mirada.no_pasan,
        BTreeMap::from([("fuera".to_owned(), NoPasa::Enlace)])
    );
    b.oye(&a);
    b.hace(&a);
    assert_eq!(
        b.lee("App.app/Contents/Actual/uno").as_deref(),
        Some("programa")
    );
    let modo = fs::metadata(b.ruta("App.app/Contents/A/uno"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(modo & 0o777, 0o755);
    assert!(!b.ruta("fuera").exists() && !b.ruta(".DS_Store").exists());
}

/// El otro Mac está comprometido, o la carpeta de aquí tiene un enlace por el camino.
#[test]
fn nada_de_lo_que_llega_se_escribe_fuera() {
    let (a, b) = dos();
    a.pone("sub/Carta.txt", "dentro", 100);
    a.mira();
    b.oye(&a);
    fs::create_dir(b.casa.join("ajena")).unwrap();
    symlink(b.casa.join("ajena"), b.ruta("sub")).unwrap();
    for t in b.es.por_hacer().unwrap() {
        if let Some(baja) = &t.trae {
            fs::copy(a.ruta(&t.entrada.ruta), baja).unwrap();
        }
        assert!(!matches!(b.es.hacer(&t), Ok(Fin::Hecha | Fin::Doble)));
    }
    assert_eq!(fs::read_dir(b.casa.join("ajena")).unwrap().count(), 0);
}

#[test]
fn mirar_solo_donde_ha_cambiado_ve_lo_mismo_que_mirarlo_todo() {
    let a = Mac::nuevo("a");
    for ruta in ["x/1.txt", "x/y/2.txt", "z/3.txt"] {
        a.pone(ruta, ruta, 100);
    }
    a.mira();
    fs::remove_dir_all(a.ruta("x/y")).unwrap();
    a.pone("x/nueva/honda/4.txt", "cuatro", 100);
    let solo = Donde::Estas(BTreeSet::from(["x".to_owned()]));
    assert!(a.es.mirar(&solo, &|| true).unwrap().hay);
    assert!(!a.mira().hay, "no quedaba nada por ver");
    let vivas = a.base.iguales_de_aqui(ID, "").unwrap();
    let vivas: Vec<&String> = vivas
        .iter()
        .filter(|(_, v)| v.entrada.cosa != Cosa::Nada)
        .map(|(r, _)| r)
        .collect();
    assert_eq!(
        vivas,
        [
            "x",
            "x/1.txt",
            "x/nueva",
            "x/nueva/honda",
            "x/nueva/honda/4.txt",
            "z",
            "z/3.txt"
        ]
    );
}

#[test]
fn cambiar_solo_una_mayuscula_llega_al_otro() {
    let (a, b) = dos();
    a.pone("carta.txt", "igual", 100);
    juntar(&a, &b);
    fs::rename(a.ruta("carta.txt"), a.ruta("Carta.txt")).unwrap();
    juntar(&a, &b);
    assert_eq!(b.hay(), ["Carta.txt"]);
}

#[test]
fn con_tres_mac_acaban_los_tres_igual_y_sin_copias_de_sobra() {
    let (a, b, c) = (Mac::nuevo("a"), Mac::nuevo("b"), Mac::nuevo("c"));
    a.pone("Carta.txt", "antes", 1_000);
    juntar(&a, &b);
    juntar(&b, &c);
    a.pone("Carta.txt", "de a", 60);
    b.pone("Carta.txt", "de b", 30);
    for _ in 0..3 {
        juntar(&a, &c);
        juntar(&b, &c);
        juntar(&a, &b);
    }
    assert_eq!(a.hay(), ["Carta (cambiado en Mac a).txt", "Carta.txt"]);
    assert_eq!((a.hay(), a.hay()), (b.hay(), c.hay()));
}

/// Al azar, siempre el mismo con el mismo número.
struct Azar(u64);

impl Azar {
    fn hasta(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Lo que ha hecho cada uno mientras no se veían, mezclado con traslados a medias. Pase lo que pase, acaban iguales y todo
/// lo que alguien escribió está en algún sitio.
#[test]
fn hagan_lo_que_hagan_los_dos_acaban_iguales_y_no_se_pierde_nada() {
    const SITIOS: [&str; 7] = [
        "a.txt",
        "x",
        "x/1.txt",
        "x/y/2.txt",
        "x/y",
        "z/3.txt",
        "b.txt",
    ];
    for semilla in 1..=60_u64 {
        let mut azar = Azar(semilla.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let macs = [Mac::nuevo("a"), Mac::nuevo("b")];
        for fase in 0..3 {
            let mut escrito: Vec<String> = Vec::new();
            for (de, mac) in macs.iter().enumerate() {
                for n in 0..azar.hasta(6) {
                    let ruta = mac.ruta(SITIOS[azar.hasta(SITIOS.len())]);
                    match azar.hasta(5) {
                        0..3 => {
                            let que = format!("{de}-{fase}-{n}");
                            let cabe = !ruta.is_dir()
                                && fs::create_dir_all(ruta.parent().unwrap()).is_ok();
                            if cabe && fs::write(&ruta, &que).is_ok() {
                                hace_un_rato(&ruta, 5 + azar.hasta(900) as u64);
                            }
                        }
                        3 if ruta.is_dir() => fs::remove_dir_all(&ruta).unwrap(),
                        3 => drop(fs::remove_file(&ruta)),
                        _ => {
                            let a = mac.ruta(SITIOS[azar.hasta(SITIOS.len())]);
                            if !a.exists() && !a.starts_with(&ruta) {
                                drop(fs::rename(&ruta, &a));
                            }
                        }
                    }
                }
                // Lo de esta vez que sigue ahí cuando acaba.
                for ruta in mac.hay() {
                    let que = mac.lee(&ruta).unwrap_or_default();
                    if que.starts_with(&format!("{de}-{fase}-")) {
                        escrito.push(que);
                    }
                }
            }
            // Se hablan a medias unas cuantas veces, y en algún traslado se corta.
            for _ in 0..azar.hasta(4) {
                let i = azar.hasta(2);
                let (uno, otro) = (&macs[i], &macs[1 - i]);
                uno.mira();
                if azar.hasta(2) == 0 {
                    uno.oye(otro);
                }
                let mut tareas = uno.es.por_hacer().unwrap();
                tareas.truncate(azar.hasta(4));
                for t in &tareas {
                    let de = otro.ruta(&t.entrada.ruta);
                    if let Some(baja) = t.trae.as_ref().filter(|_| de.is_file()) {
                        fs::copy(de, baja).unwrap();
                    }
                    drop(uno.es.hacer(t));
                }
            }
            juntar(&macs[0], &macs[1]);
            let hay: Vec<String> = macs[0]
                .hay()
                .iter()
                .filter_map(|r| macs[0].lee(r))
                .collect();
            for que in escrito {
                assert!(
                    hay.contains(&que),
                    "semilla {semilla}, fase {fase}: falta {que} en {hay:?}"
                );
            }
        }
    }
}
