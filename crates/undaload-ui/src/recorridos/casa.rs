//! Alguien de casa manda algo. El otro aparato es de mentira y está en este Mac: a la red de verdad no sale nada.

use std::path::{Path, PathBuf};

use rune::Key;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::UnboundedReceiver;
use undaload_casa::vecindad::{Estado, Llegado, Marcha, Opciones, Paso, Respuesta, Vecindad};
use undaload_casa::{Huella, Identidad, Red};
use undaload_engines::store::VeredictoMalware;
use undaload_engines::store::carpetas::DE_CASA;

use super::llegar::{MALO, ya_mirados};
use super::{Persona, casa, escribir, mac, recorrido};
use crate::casa::Cuadro;
use crate::reproduccion::Fase;
use crate::state::{Dialogo, Pantalla, State, Verificacion};

/// El aparato de Marta, que ya sabe dónde está este Mac.
pub(super) struct Vecino {
    hilos: Runtime,
    suya: Vecindad,
    este_mac: Huella,
    /// Lo que le llegue; sin nadie que lo recoja, su lado se cerraría.
    _llegan: UnboundedReceiver<Llegado>,
}

pub(super) const MARTA: &str = "Móvil de Marta";

impl Vecino {
    /// La persona enciende lo de casa y Marta la encuentra.
    pub(super) fn nuevo(p: &mut Persona) -> Self {
        p.rt.update(|s, _| s.ir_a(Pantalla::Compartir));
        p.pulsa("encender-casa");
        let donde = |s: &State| match &s.casa.gente.estado {
            Estado::Encendida(donde) => donde.first().copied(),
            _ => None,
        };
        p.hasta("se escucha en casa", |s| donde(s).is_some());
        let (ip, puerto) = donde(p.s()).expect("se acaba de ver");
        assert!(ip.is_loopback(), "{ip}: esto no puede salir de este Mac");
        let hilos = Runtime::new().expect("hilos");
        let llegada = casa().join("de Marta");
        std::fs::create_dir_all(&llegada).expect("carpeta");
        let (suya, llegan) = {
            let _dentro = hilos.enter();
            let (suya, llegan) = Vecindad::nueva(Opciones {
                identidad: Identidad::nueva().expect("identidad"),
                alias: MARTA.to_owned(),
                llegada: Box::new(move || llegada.clone()),
                conocidos: Vec::new(),
                guardar: Box::new(|_| {}),
                puerto: Some(0),
                suyo: None,
            });
            suya.encender_en(vec![Red::propia()]);
            (suya, llegan)
        };
        let este_mac = hilos
            .block_on(suya.llamar(&format!("{ip}:{puerto}")))
            .expect("contesta");
        Self {
            hilos,
            suya,
            este_mac,
            _llegan: llegan,
        }
    }

    /// Manda un archivo y espera a que en el Mac pregunten. Devuelve cuál es la pregunta.
    pub(super) fn manda(&self, p: &mut Persona, nombre: &str, datos: &[u8]) -> u64 {
        let ruta = casa().join("de Marta").join(nombre);
        escribir(&ruta, datos);
        {
            let _dentro = self.hilos.enter();
            self.suya.enviar(self.este_mac, vec![ruta], None);
        }
        p.hasta("se pregunta", |s| {
            let piden = s.casa.gente.peticiones.first();
            piden.is_some_and(|p| p.muestra.iter().any(|m| m == nombre))
        });
        p.s().casa.gente.peticiones[0].id
    }

    /// Dice que sí a lo primero que le pidan.
    fn acepta(&self, p: &mut Persona) {
        let pide = || {
            let foto = self.suya.mirar();
            let foto = foto.borrow();
            foto.peticiones.first().map(|p| p.id)
        };
        p.hasta("se le pregunta a Marta", |_| pide().is_some());
        let _dentro = self.hilos.enter();
        self.suya.responder(pide().expect("espera"), Respuesta::Si);
    }

    /// Por dónde va en su pantalla lo de emparejarse.
    fn paso(&self) -> Option<Paso> {
        let foto = self.suya.mirar();
        let foto = foto.borrow();
        foto.pareja.as_ref().map(|p| p.paso.clone())
    }

    /// Cómo ha acabado lo último que mandó.
    fn acabo(&self) -> Option<Marcha> {
        let foto = self.suya.mirar();
        let foto = foto.borrow();
        foto.traslados.first().map(|t| t.marcha.clone())
    }
}

/// Lo que ha llegado de casa, por su identificador.
pub(super) fn llegadas(s: &State) -> Vec<(String, PathBuf)> {
    let filas = s.filas().into_iter();
    let suyas = filas.filter(|f| f.id.starts_with(DE_CASA));
    suyas
        .filter_map(|f| Some((f.id.clone(), PathBuf::from(f.ruta.clone()?))))
        .collect()
}

/// Donde esté el teclado, que al salir el cuadro es el campo.
fn teclea(p: &mut Persona, texto: &str) {
    for una in texto.chars() {
        p.tecla(Key::Text(una.to_string()));
    }
}

fn analizada(s: &State, id: &str) -> bool {
    matches!(s.verificaciones.get(id), Some(Verificacion::Hecha(_)))
}

recorrido!(
    /// Marta manda tres cosas. La primera se acepta: llega igual, se analiza, sale en la Biblioteca y se avisa. La
    /// segunda es mala y se aparta. A la tercera se le dice que no, y no llega nada.
    recibir_de_otro_aparato_de_casa,
    || {
        const FOTO: &[u8] = b"la foto de Marta";
        ya_mirados(&[FOTO], VeredictoMalware::Limpio);
        ya_mirados(&[MALO], VeredictoMalware::Malware);
        let bajadas = casa().join("Downloads/Undaload");
        let mut p = Persona::abre();
        let marta = Vecino::nuevo(&mut p);

        p.rt.update(|s, _| s.ir_a(Pantalla::Ajustes));
        let pide = marta.manda(&mut p, "Foto.epub", FOTO);
        assert!(matches!(p.s().dialogo, Some(Dialogo::Casa(Cuadro::Piden(id))) if id == pide));
        assert!(p.lee(MARTA) && p.lee("Foto.epub"));
        assert!(!hay(&bajadas, "Foto"), "antes del sí no llega nada");
        let avisos = mac::avisos();
        assert!(
            avisos
                .iter()
                .any(|a| a.titulo == format!("{MARTA} te manda algo"))
        );
        p.pulsa("aceptar-peticion");
        p.hasta("llega y se analiza", |s| {
            llegadas(s).first().is_some_and(|(id, _)| analizada(s, id))
        });
        let (id, ruta) = llegadas(p.s()).remove(0);
        assert_eq!(std::fs::read(&ruta).expect("está"), FOTO);
        assert_eq!(ruta.parent(), Some(&*bajadas));
        p.hasta("sale en la Biblioteca", |s| {
            let fichas = &s.biblioteca.fichas;
            fichas.iter().any(|f| f.e.ruta == ruta && !f.e.falta)
        });
        let suyos: Vec<_> = mac::avisos().into_iter().filter(|a| a.id == id).collect();
        assert_eq!(suyos.len(), 1, "una vez y no dos: {suyos:?}");

        marta.manda(&mut p, "Factura.bin", MALO);
        p.pulsa("aceptar-peticion");
        p.hasta("se aparta", |s| {
            let de_casa = llegadas(s);
            let mala = de_casa.iter().find(|(otra, _)| *otra != id);
            mala.is_some_and(|(id, _)| crate::reproduccion::con_malware(s, id))
        });

        marta.manda(&mut p, "No.epub", b"esto no lo quiero");
        // Cerrar sin contestar es que no.
        p.tecla(Key::Escape);
        p.hasta("Marta lo sabe", |_| {
            matches!(marta.acabo(), Some(Marcha::Fallo(_)))
        });
        assert!(!hay(&bajadas, "No."));
        assert_eq!(llegadas(p.s()).len(), 2);
        p.cierra();
        // Lo de casa sigue encendido al volver, sin tocar nada.
        let mut p = Persona::abre();
        p.hasta("se escucha otra vez", |s| {
            matches!(s.casa.gente.estado, Estado::Encendida(_))
        });
    }
);

recorrido!(
    /// Se le manda algo a Marta desde el cuadro de enviar, y le llega. Luego se emparejan, primero escribiendo
    /// en el suyo el número de aquí y después al revés, y lo suyo entra sin preguntar.
    mandar_a_otro_aparato_y_emparejarse,
    || {
        const MIO: &[u8] = b"lo que se le manda";
        let mio = casa().join("Desktop/Para Marta.txt");
        escribir(&mio, MIO);
        let mut p = Persona::abre();
        let marta = Vecino::nuevo(&mut p);
        let suyo = |s: &State| {
            let hay = s.casa.gente.aparatos.iter();
            hay.clone().find(|a| a.nombre == MARTA).cloned()
        };
        p.hasta("se la ve", |s| suyo(s).is_some_and(|a| a.presente));

        p.rt.update(move |s, _| crate::casa::proponer_enviar(s, vec![mio], None, None));
        p.pulsa_el_de(&format!("Mandarlo a {MARTA}"));
        assert!(p.s().dialogo.is_none());
        marta.acepta(&mut p);
        let llega = casa().join("de Marta/Para Marta.txt");
        p.hasta("le llega", |_| {
            std::fs::read(&llega).is_ok_and(|d| d == MIO)
        });

        let aparato = suyo(p.s()).expect("está");
        assert!(!aparato.de_confianza);
        let otra_vez = aparato.clone();
        p.rt.update(move |s, _| crate::casa::emparejar(s, &aparato));
        p.hasta("sale el número y a ella se le pide", |s| {
            let paso = s.casa.gente.pareja.as_ref().map(|p| &p.paso);
            matches!(paso, Some(Paso::Ensena { .. }))
                && matches!(marta.paso(), Some(Paso::Escribe { .. }))
        });
        let Some(Paso::Ensena { numero, .. }) =
            p.s().casa.gente.pareja.as_ref().map(|p| p.paso.clone())
        else {
            panic!("sale aquí");
        };
        assert!(p.lee(&numero.leido()));
        assert!(marta.suya.escribir_numero(numero.cifras()));
        p.hasta("falta confirmarlo", |s| {
            let paso = s.casa.gente.pareja.as_ref().map(|p| &p.paso);
            matches!(paso, Some(Paso::Confirma))
        });
        p.pulsa("confirmar-pareja");
        p.hasta("es de confianza", |s| {
            suyo(s).is_some_and(|a| a.de_confianza)
        });
        assert!(p.lee("Emparejados"));
        p.pulsa("cancelar");

        // Al revés: llama ella y se escribe aquí. Primero un número que no es, sin tocar el ratón.
        p.rt.update(move |s, _| crate::casa::olvidar(s, &otra_vez.huella));
        let (suya, este_mac) = (marta.suya.clone(), marta.este_mac);
        let fin = marta
            .hilos
            .spawn(async move { suya.emparejar(&este_mac).await });
        p.hasta("se pide aquí", |s| {
            let paso = s.casa.gente.pareja.as_ref().map(|p| &p.paso);
            matches!(paso, Some(Paso::Escribe { .. }))
        });
        let Some(Paso::Ensena { numero, .. }) = marta.paso() else {
            panic!("sale en el suyo");
        };
        assert!(!p.lee(&numero.leido()) && !p.lee(numero.cifras()));
        let malo = if numero.cifras() == "000000" {
            "000001"
        } else {
            "000000"
        };
        teclea(&mut p, malo);
        p.hasta("no es ese", |s| {
            let paso = s.casa.gente.pareja.as_ref().map(|p| &p.paso);
            matches!(paso, Some(Paso::Escribe { quedan: 2 }))
        });
        assert!(p.lee("Ese no es. Quedan 2 intentos."));
        teclea(&mut p, numero.cifras());
        p.hasta("falta que lo confirme ella", |s| {
            let paso = s.casa.gente.pareja.as_ref().map(|p| &p.paso);
            matches!(paso, Some(Paso::Falta))
        });
        assert!(!suyo(p.s()).is_some_and(|a| a.de_confianza));
        marta.suya.confirmar_pareja();
        p.hasta("es de confianza otra vez", |s| {
            suyo(s).is_some_and(|a| a.de_confianza)
        });
        assert_eq!(marta.hilos.block_on(fin).expect("acaba"), Ok(()));
        assert!(p.lee("Emparejados"));
        p.pulsa("cancelar");
        // Ella se equivoca tres veces. Con otro número sí.
        let otra_vez = suyo(p.s()).expect("está");
        p.rt.update(move |s, _| {
            crate::casa::olvidar(s, &otra_vez.huella);
            crate::casa::emparejar(s, &otra_vez);
        });
        let el_de_aqui = |s: &State, intentos: u8| match &s.casa.gente.pareja.as_ref()?.paso {
            Paso::Ensena { numero, quedan } if *quedan == intentos => Some(numero.clone()),
            _ => None,
        };
        let mut gastado = None;
        for quedan in [3, 2, 1] {
            p.hasta("se le pide a ella", |s| {
                el_de_aqui(s, quedan).is_some() && marta.paso() == Some(Paso::Escribe { quedan })
            });
            let numero = el_de_aqui(p.s(), quedan).expect("sale aquí");
            let malo = if numero.cifras() == "000000" {
                "000001"
            } else {
                "000000"
            };
            assert!(marta.suya.escribir_numero(malo));
            gastado = Some(numero);
        }
        p.hasta_ver("Ese número ya no vale");
        p.pulsa("otro-numero");
        p.hasta("sale otro", |s| {
            el_de_aqui(s, 3).is_some() && marta.paso() == Some(Paso::Escribe { quedan: 3 })
        });
        let numero = el_de_aqui(p.s(), 3).expect("sale aquí");
        assert_ne!(gastado, Some(numero.clone()));
        assert!(marta.suya.escribir_numero(numero.cifras()));
        p.hasta("falta confirmarlo", |s| {
            let paso = s.casa.gente.pareja.as_ref().map(|p| &p.paso);
            matches!(paso, Some(Paso::Confirma))
        });
        p.pulsa("confirmar-pareja");
        p.hasta("a la tercera", |s| suyo(s).is_some_and(|a| a.de_confianza));
        p.hasta_ver("Emparejados");
        p.pulsa("cancelar");

        let ruta = casa().join("de Marta/Sin preguntar.txt");
        escribir(&ruta, b"entra");
        {
            let _dentro = marta.hilos.enter();
            marta.suya.enviar(marta.este_mac, vec![ruta], None);
        }
        p.hasta("entra sin preguntar", |s| !llegadas(s).is_empty());
        assert!(p.s().casa.gente.peticiones.is_empty());
    }
);

recorrido!(
    /// Un código para quien no tiene nada instalado y otro para el móvil. Sin wifi se dice que no se puede, y al
    /// volver no sale uno que ya nadie espera.
    los_codigos_para_un_navegador_y_para_el_movil,
    || {
        let mio = casa().join("Desktop/Mio.txt");
        escribir(&mio, b"mio");
        let mut p = Persona::abre();
        let _marta = Vecino::nuevo(&mut p);
        let invitado =
            |s: &State| matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Invitado { .. })));
        let movil = |s: &State| matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Movil(_))));
        p.pulsa_el_de("Recibir de un navegador");
        p.hasta("sale el de un navegador", invitado);
        p.tecla(Key::Escape);
        p.pulsa("encender-movil");
        p.hasta("sale el del móvil", movil);
        p.pulsa("otro-codigo");
        p.hasta("sale otro", movil);
        p.tecla(Key::Escape);

        mac::sin_wifi(true);
        p.rt.update(|s, _| {
            crate::casa::retirar_invitacion(s);
            crate::casa::poner_al_dia(s);
        });
        p.hasta("se queda sin red", |s| s.casa.web.fallo.is_some());
        // En su sección ya no se ofrece; al enviar algo, sí.
        p.rt.update(move |s, _| crate::casa::proponer_enviar(s, vec![mio], None, None));
        p.pulsa("enviar-a-un-navegador");
        p.hasta_ver("Ahora no se puede: este Mac no está conectado a ninguna red de casa");
        mac::sin_wifi(false);
        p.rt.update(|s, _| crate::casa::poner_al_dia(s));
        p.hasta("vuelve la red", |s| !s.casa.web.direcciones.is_empty());
        p.sin_que("sale un código sin pedirlo", invitado);
    }
);

recorrido!(
    /// Marta manda una carpeta con dos vídeos. Cada uno se abre desde la Biblioteca, y al volver a por él por su número
    /// es el mismo.
    ver_un_video_de_una_carpeta_que_mandan,
    || {
        // Con su cabecera: si no pareciera un vídeo, antes de abrirlo se preguntaría.
        let video = |de: u8| {
            let mut v = b"\0\0\0\x18ftypisom\0\0\x02\0isommp42".to_vec();
            v.resize(400_000, de);
            v
        };
        let videos = [
            ("La salida (1951).mp4", video(7)),
            ("La vuelta (1952).mp4", video(8)),
        ];
        ya_mirados(&[&videos[0].1, &videos[1].1], VeredictoMalware::Limpio);
        let mut p = Persona::abre();
        let marta = Vecino::nuevo(&mut p);
        let viaje = casa().join("de Marta/Viaje");
        for (nombre, datos) in &videos {
            escribir(&viaje.join(nombre), datos);
        }
        {
            let _dentro = marta.hilos.enter();
            marta.suya.enviar(marta.este_mac, vec![viaje], None);
        }
        p.hasta("se pregunta", |s| !s.casa.gente.peticiones.is_empty());
        p.pulsa("aceptar-peticion");
        p.hasta("llega y se analiza", |s| {
            llegadas(s).first().is_some_and(|(id, _)| analizada(s, id))
        });
        let (id, carpeta) = llegadas(p.s()).remove(0);
        assert!(carpeta.is_dir(), "{carpeta:?}");
        p.hasta("salen los dos en la Biblioteca", |s| {
            let suyas = s.biblioteca.fichas.iter();
            suyas.filter(|f| f.e.ruta.starts_with(&carpeta)).count() == 2
        });
        let se_abre = |p: &mut Persona, ruta: &Path| {
            // Aquí no hay mpv: al ir a pedírselo, el archivo ya se está sirviendo.
            let se_ve = |s: &State| {
                let v = s.viendo.as_ref();
                v.is_some_and(|v| v.ruta == *ruta && v.fase == Fase::Instalando)
            };
            p.hasta("se abre, o se dice por qué no", |s| {
                let mal = s.aviso.as_ref().is_some_and(|a| a.tono.malo());
                se_ve(s) || mal || s.dialogo.is_some()
            });
            let s = p.s();
            assert!(se_ve(s), "{:?} {:?}", s.aviso, s.dialogo);
            s.viendo.as_ref().expect("se ve").indice
        };
        let mut numeros = Vec::new();
        // Lo que se dijo al llegar ya no cuenta.
        p.rt.update(|s, _| s.aviso = None);
        for (nombre, _) in &videos {
            let ruta = carpeta.join(nombre);
            let suya = p.s().biblioteca.fichas.iter().find(|f| f.e.ruta == ruta);
            let ficha = suya.expect("su ficha").e.id;
            p.rt.update(move |s, tx| crate::biblioteca::acciones::abrir(s, &[ficha], tx));
            let numero = se_abre(&mut p, &ruta);
            p.rt.update(|s, _| crate::reproduccion::cerrar(s));
            let (de, suya) = (id.clone(), ruta.clone());
            p.rt.update(move |s, _| crate::reproduccion::ver_archivo(s, &de, numero, suya));
            assert_eq!(se_abre(&mut p, &ruta), numero);
            p.rt.update(|s, _| crate::reproduccion::cerrar(s));
            numeros.push(numero);
        }
        assert_ne!(numeros[0], numeros[1]);
    }
);

/// Un navegador en otro aparato, que no tiene nada instalado. Aquí llama a este mismo Mac.
struct Navegador {
    hilos: Runtime,
    cliente: reqwest::Client,
}

/// Lo que contesta la página.
type Dicho = (u16, serde_json::Value, Option<String>);

impl Navegador {
    fn nuevo() -> Self {
        let cliente = reqwest::Client::builder()
            .no_proxy()
            // «No conoce a este Mac: es normal, sigue».
            .danger_accept_invalid_certs(true)
            .build()
            .expect("cliente");
        Self {
            hilos: Runtime::new().expect("hilos"),
            cliente,
        }
    }

    /// Pide lo mismo que la página, con sus cabeceras. Nada si ahí no escucha nadie.
    async fn pide(
        cliente: reqwest::Client,
        (sitio, camino): (String, String),
        galleta: String,
        cuerpo: Option<Vec<u8>>,
    ) -> Option<Dicho> {
        let url = format!("{sitio}{camino}");
        let pide = match cuerpo {
            Some(c) => cliente.post(url).header("Origin", &sitio).body(c),
            None => cliente.get(url),
        };
        let r = pide
            .header("Cookie", galleta)
            .header("Content-Type", "application/json")
            .send()
            .await
            .ok()?;
        let galleta = r.headers().get("set-cookie");
        let galleta = galleta.and_then(|g| Some(g.to_str().ok()?.split(';').next()?.to_owned()));
        let estado = r.status().as_u16();
        let cuerpo = r.bytes().await.ok()?;
        let dicho = serde_json::from_slice(&cuerpo).unwrap_or_default();
        Some((estado, dicho, galleta))
    }

    /// Lo mismo, mientras la app sigue a lo suyo: hay cosas que contesta ella.
    fn con_la_app(
        &self,
        p: &mut Persona,
        a_donde: (&str, &str),
        galleta: &str,
        cuerpo: Option<Vec<u8>>,
    ) -> Dicho {
        let a_donde = (a_donde.0.to_owned(), a_donde.1.to_owned());
        let pide = Self::pide(self.cliente.clone(), a_donde, galleta.to_owned(), cuerpo);
        let espera = self.hilos.spawn(pide);
        p.hasta("contesta", |_| espera.is_finished());
        let dicho = self.hilos.block_on(espera).expect("acaba");
        dicho.expect("ahí no escucha nadie")
    }

    /// Sigue el enlace, elige un archivo y lo manda. En el Mac se acepta cuando sale.
    fn manda(&self, p: &mut Persona, enlace: &str, nombre: &str, datos: &'static [u8]) {
        let (sitio, codigo) = enlace.split_once("/#i=").expect("lleva su secreto");
        assert!(
            sitio.starts_with("https://127.0.0.1:"),
            "{sitio}: no puede salir de este Mac"
        );
        let ya = |camino: &str, galleta: &str, cuerpo: Option<Vec<u8>>| {
            let a_donde = (sitio.to_owned(), camino.to_owned());
            let pide = Self::pide(self.cliente.clone(), a_donde, galleta.to_owned(), cuerpo);
            self.hilos.block_on(pide)
        };
        let portada = ya("/", "", None).expect("en ese enlace no escucha nadie");
        assert_eq!(portada.0, 200);
        let entra = serde_json::json!({ "codigo": codigo }).to_string();
        let (estado, dicho, galleta) = ya("/api/entrar", "", Some(entra.into())).expect("entra");
        assert_eq!(estado, 200, "{dicho}");
        let galleta = galleta.expect("se le reconoce");
        let (_, yo, _) = ya("/api/yo", &galleta, None).expect("contesta");
        assert_eq!(
            (&yo["invitado"], &yo["deja"]),
            (&true.into(), &true.into()),
            "{yo}"
        );

        // La página espera ahí hasta que en el Mac digan que sí.
        let pide = serde_json::json!([{ "nombre": nombre, "mide": datos.len() }]).to_string();
        let a_donde = (sitio.to_owned(), "/api/subir".to_owned());
        let espera = Self::pide(
            self.cliente.clone(),
            a_donde,
            galleta.clone(),
            Some(pide.into()),
        );
        let espera = self.hilos.spawn(espera);
        p.hasta("sale en el Mac para aceptarlo", |s| {
            matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Piden(_))))
        });
        assert!(p.lee(nombre));
        assert!(
            !hay(&casa().join("Downloads/Undaload"), nombre),
            "antes del sí no llega nada"
        );
        p.pulsa("aceptar-peticion");
        p.hasta("se le deja", |_| espera.is_finished());
        let (estado, acuerdo, _) = self
            .hilos
            .block_on(espera)
            .expect("acaba")
            .expect("contesta");
        assert_eq!(estado, 200, "{acuerdo}");
        let suyo = |v: &serde_json::Value| v.as_str().expect("lo dice").to_owned();
        let camino = format!(
            "/subir?sessionId={}&fileId=0&token={}",
            suyo(&acuerdo["sessionId"]),
            suyo(&acuerdo["files"]["0"])
        );
        let (estado, dicho, _) = ya(&camino, &galleta, Some(datos.to_vec())).expect("sube");
        assert_eq!(estado, 200, "{dicho}");
        p.hasta("llega igual", |s| {
            let suyas = llegadas(s).into_iter();
            suyas
                .map(|(_, r)| r)
                .any(|r| std::fs::read(r).is_ok_and(|d| d == datos))
        });
    }
}

/// El enlace que se enseña, cuando lleva un rato a la vista: la página no se apaga con él delante.
fn enlace_a_la_vista(p: &mut Persona) -> String {
    p.hasta("sale su código", |s| {
        matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Invitado { .. })))
    });
    p.sin_que("se cierra solo", |s| s.dialogo.is_none());
    match &p.s().dialogo {
        Some(Dialogo::Casa(Cuadro::Invitado { enlace, .. })) => enlace.url.clone(),
        otro => panic!("no se ve el enlace: {otro:?}"),
    }
}

recorrido!(
    /// Alguien que no tiene nada instalado sigue el enlace que se enseña y manda un archivo. Con el móvil apagado,
    /// al volver a abrir el cuadro, con el mismo enlace otra vez, nada más retirarlo y con el móvil encendido.
    recibir_algo_de_un_navegador,
    || {
        const COSAS: [(&str, &[u8]); 5] = [
            ("Una.epub", b"la primera"),
            ("Dos.epub", b"la segunda"),
            ("Tres.epub", b"la tercera"),
            ("Cuatro.epub", b"la cuarta"),
            ("Cinco.epub", b"la quinta"),
        ];
        ya_mirados(&COSAS.map(|(_, d)| d), VeredictoMalware::Limpio);
        let mut p = Persona::abre();
        let _marta = Vecino::nuevo(&mut p);
        let fuera = Navegador::nuevo();
        let manda = |p: &mut Persona, cual: usize| {
            let enlace = enlace_a_la_vista(p);
            fuera.manda(p, &enlace, COSAS[cual].0, COSAS[cual].1);
            enlace
        };
        assert!(!p.s().casa.recuerdo.movil);
        p.pulsa_el_de("Recibir de un navegador");
        let primero = manda(&mut p, 0);

        p.pulsa_el_de("Recibir de un navegador");
        let _ = enlace_a_la_vista(&mut p);
        p.tecla(Key::Escape);
        p.pulsa_el_de("Recibir de un navegador");
        let otro = manda(&mut p, 1);
        assert_ne!(primero, otro);

        p.pulsa("ver-invitacion");
        assert_eq!(manda(&mut p, 2), otro, "sigue valiendo el mismo");

        // Con los botones de compartir arriba y tres cosas ya recibidas, su fila queda por debajo de la ventana.
        p.trae("retirar-invitacion");
        p.pulsa("retirar-invitacion");
        p.pulsa_el_de("Recibir de un navegador");
        manda(&mut p, 3);

        // Su interruptor queda más abajo de lo que se ve.
        p.rt.update(|s, _| crate::casa::encender_movil(s, true));
        p.hasta("sale el del móvil", |s| {
            matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Movil(_))))
        });
        p.tecla(Key::Escape);
        p.pulsa_el_de("Recibir de un navegador");
        manda(&mut p, 4);
        assert_eq!(llegadas(p.s()).len(), 5);
    }
);

recorrido!(
    /// Con la app oculta las portadas se cierran para gastar menos, y es cuando se usa el móvil: al pedir una por su página
    /// tiene que llegar igual. Llegaba un «no hay», y en la pantalla bloqueada faltaba la de lo que sonaba.
    una_portada_cerrada_llega_al_movil_por_su_pagina,
    || {
        let mut video = b"\0\0\0\x18ftypisom\0\0\x02\0isommp42".to_vec();
        video.resize(400_000, 7);
        ya_mirados(&[&video], VeredictoMalware::Limpio);
        let mut p = Persona::abre();
        let marta = Vecino::nuevo(&mut p);
        marta.manda(&mut p, "La salida (1951).mp4", &video);
        p.pulsa("aceptar-peticion");
        p.hasta("llega y se analiza", |s| {
            llegadas(s).first().is_some_and(|(id, _)| analizada(s, id))
        });
        let ruta = llegadas(p.s()).remove(0).1;
        let suya = |s: &State| {
            let fichas = s.biblioteca.fichas.iter();
            fichas.clone().find(|f| f.e.ruta == ruta).cloned()
        };
        p.hasta("sale en la Biblioteca", |s| suya(s).is_some());
        let ficha = suya(p.s()).expect("se acaba de ver");

        p.rt.update(|s, _| crate::casa::encender_movil(s, true));
        p.hasta("sale el código", |s| {
            matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Movil(_))))
        });
        let Some(Dialogo::Casa(Cuadro::Movil(enlace))) = &p.s().dialogo else {
            panic!("se acaba de ver");
        };
        let url = enlace.url.clone();
        let (_, codigo) = url.split_once("/#c=").expect("lleva su secreto");
        // El código lleva el nombre del Mac, y para saber dónde está habría que preguntar en la red de casa.
        let [(ip, puerto)] = p.s().casa.web.direcciones[..] else {
            panic!("en más de un sitio: {:?}", p.s().casa.web.direcciones);
        };
        assert!(ip.is_loopback(), "{ip}: no puede salir de este Mac");
        let sitio = &*format!("https://{ip}:{puerto}");
        let movil = Navegador::nuevo();
        let entra = serde_json::json!({ "codigo": codigo }).to_string();
        let (estado, dicho, galleta) =
            movil.con_la_app(&mut p, (sitio, "/api/entrar"), "", Some(entra.into()));
        assert_eq!(estado, 200, "{dicho}");
        let galleta = galleta.expect("se le reconoce");
        p.hasta("se pregunta en el Mac", |s| {
            matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Aceptar(_))))
        });
        p.pulsa("aceptar-movil");
        p.hasta("entra", |s| !s.casa.web.moviles.is_empty());

        let otra = std::sync::Arc::clone(&ficha);
        p.rt.update(move |s, _| {
            crate::caratulas::llenar_de_muestra(s, &otra);
            // Lo que hace la app al rato de ocultarse.
            crate::caratulas::aligerar(s);
        });
        assert!(crate::caratulas::cerrada(p.s(), &ficha));
        let camino = format!("/caratula/{}", ficha.e.id);
        let (estado, dicho, _) = movil.con_la_app(&mut p, (sitio, &camino), &galleta, None);
        assert_eq!(estado, 200, "{dicho}");
    }
);

fn hay(carpeta: &Path, principio: &str) -> bool {
    let dentro = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
    dentro
        .into_iter()
        .any(|e| e.file_name().to_string_lossy().starts_with(principio))
}
