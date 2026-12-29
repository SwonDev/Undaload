//! Lo que se queda a medias al cerrar sigue al abrir.

use undaload_engines::EstadoDescarga;
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::musica::Lista;
use undaload_engines::store::{Instalada, Mirada, Store};
use undaload_sources::SourceKind;
use undaload_sources::red_privada::EstadoTor;

use super::internet::Servidor;
use super::{Persona, casa, con_ajustes, datos, escribir, recorrido};
use crate::biblioteca::cerca::Cerca;
use crate::consultor::ahora;
use crate::noche::Cita;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, Pantalla};

recorrido!(
    /// Una descarga, lo de esta noche, una conversación y la sección en la que se estaba.
    al_reabrir_sigue_todo,
    || {
        let datos_de = vec![7_u8; 1_500_000];
        let servidor = Servidor::lento(&[("Largo.bin", &datos_de)]);
        con_ajustes(|p| p.seccion = Pantalla::Fuentes.id().to_owned());
        let mut p = Persona::abre();
        assert_eq!(p.s().pantalla, Pantalla::Fuentes);
        p.baja(&servidor.url("Largo.bin"));
        p.hasta("empieza", |s| {
            s.filas()
                .first()
                .is_some_and(|f| f.progreso > 0.0 && !f.terminada())
        });
        let id = p.s().filas()[0].id.clone();
        let cita = Cita {
            clave: "otra".into(),
            id: Some(id.clone()),
            titulo: "Largo".into(),
            para: ahora() + 6 * 3_600,
            pedida: ahora(),
            avisada: false,
            tarde: false,
            adulta: false,
        };
        p.rt.update(move |s, _| {
            crate::runtime::preferir(s, |p| p.noche.citas.push(cita));
            s.ir_a(Pantalla::Asistente);
        });
        p.mira();
        p.rt.click_by_role("textbox", "Mensaje para Undine");
        p.rt.paste("Hola");
        p.tecla(rune::Key::Enter);
        p.hasta("queda dicho", |s| !s.mensajes.is_empty());
        p.cierra();

        let mut p = Persona::abre();
        assert_eq!(p.s().pantalla, Pantalla::Asistente);
        assert_eq!(p.s().preferencias.noche.citas.len(), 1);
        p.hasta("sigue y acaba", |s| {
            s.filas()
                .iter()
                .any(|f| f.id == id && f.estado == EstadoDescarga::Completada)
        });
        p.hasta("vuelve la conversación", |s| {
            s.conversaciones.lista.len() == 1 && !s.mensajes.is_empty()
        });
    }
);

recorrido!(
    /// Recién abierta y sin nada que hacer, los torrents no escuchan ni llaman a nadie. Basta empezar a escribir en
    /// Buscar para que estén a punto, y mientras tanto no se dice que falte nada.
    sin_nada_que_bajar_no_escucha_hasta_que_se_busca,
    || {
        con_ajustes(|p| p.seccion = Pantalla::Buscar.id().to_owned());
        let mut p = Persona::abre();
        p.hasta("ha mirado qué hay", |s| {
            s.motores.contains(&undaload_engines::EngineKind::Rqbit)
        });
        p.sin_que("escucha sin nada que hacer", |s| {
            s.entorno.motores.puerto_escucha().is_some()
        });
        assert!(p.s().entorno.motores.en_espera());
        assert!(p.s().fallos_motor.is_empty() && p.s().averias.is_empty());
        p.rt.click_by_role("textbox", "Buscar");
        p.rt.paste("M");
        p.hasta("escucha", |s| s.entorno.motores.puerto_escucha().is_some());
    }
);

/// ¿Ha empezado a arrancar aMule? Es lo primero que se crea entonces, y hasta después no se piden las listas de servidores ni
/// las de Kad, ni se lanza `amuled`. Su configuración no vale para saberlo: al abrir la app ya se apuntan en ella los límites
/// de velocidad.
fn arranca_ed2k() -> bool {
    datos().join("amule/temp").exists()
}

/// Abre la app con aMule en su sitio.
fn abre_con_amule() -> Persona {
    let suyos = datos().join("amule/aMule.app/Contents/MacOS");
    for programa in ["amuled", "amuleapi"] {
        escribir(&suyos.join(programa), b"no se llega a ejecutar");
    }
    Persona::abre()
}

/// aMule acaba de instalarse y de comprobarse, o ya lo estaba al abrir.
fn amule_esta_listo(p: &mut Persona) {
    p.rt.update(|s, _| {
        let listo = Evento::Componente(Componente::Amule, EstadoComponente::Listo);
        runtime::aplicar(s, listo);
    });
}

/// Quien ya usaba la app, sin nada que bajar ni compartir: aMule acaba de instalarse y de
/// comprobarse. Lo que hacen esas dos cosas lo mira `comprobar_amule_no_llega_a_la_red`, en `undaload-engines`: aquí, encerrado,
/// no se puede lanzar otra caja. Si algo intentara salir a Internet por el camino, `undaload-encierro` haría fallar esto.
fn sin_nada_que_bajar_con_amule() -> Persona {
    con_ajustes(|_| ());
    con_amule_en_espera()
}

fn con_amule_en_espera() -> Persona {
    let mut p = abre_con_amule();
    p.mira();
    if matches!(p.s().dialogo, Some(Dialogo::Estreno)) {
        p.tecla(rune::Key::Escape);
    }
    assert!(p.s().dialogo.is_none(), "{:?}", p.s().dialogo);
    assert!(p.s().preferencias.ed2k, "viene encendido");
    p.hasta("ha mirado qué hay", |s| {
        s.motores.contains(&undaload_engines::EngineKind::Rqbit)
    });
    amule_esta_listo(&mut p);
    assert!(p.s().entorno.motores.ed2k_aplazado(), "espera");
    p.sin_que("eD2k arranca sin nada que hacer", |_| arranca_ed2k());
    p
}

recorrido!(
    /// Lo dice `docs/privacidad.md`: eD2k no se conecta hasta que se empieza a escribir en Buscar.
    ed2k_no_se_conecta_hasta_que_se_busca,
    || {
        let mut p = sin_nada_que_bajar_con_amule();
        p.rt.click_by_role("textbox", "Buscar");
        p.sin_que("arranca solo con pulsar en Buscar", |_| arranca_ed2k());
        p.rt.paste("M");
        p.hasta("eD2k arranca", |_| arranca_ed2k());
    }
);

recorrido!(
    /// O hasta que se va a añadir algo.
    ed2k_no_se_conecta_hasta_que_se_anade,
    || {
        let mut p = sin_nada_que_bajar_con_amule();
        p.pulsa("abrir-anadir");
        p.hasta("eD2k arranca", |_| arranca_ed2k());
    }
);

recorrido!(
    /// Y si se apaga antes, tampoco después: arrancan los torrents, y eD2k no.
    ed2k_apagado_antes_de_buscar_no_se_conecta_nunca,
    || {
        let mut p = sin_nada_que_bajar_con_amule();
        p.rt.update(|s, _| runtime::apagar_ed2k(s));
        p.rt.click_by_role("textbox", "Buscar");
        p.rt.paste("M");
        p.hasta("los torrents escuchan", |s| {
            s.entorno.motores.puerto_escucha().is_some()
        });
        p.sin_que("eD2k arranca apagado", |_| arranca_ed2k());
        amule_esta_listo(&mut p);
        p.sin_que("eD2k arranca al volver a instalarse", |_| arranca_ed2k());
    }
);

recorrido!(
    /// Recién instalada: abrirla, recorrerla, escribir en Buscar y abrir Añadir no toca la carpeta Descargas ni la red de
    /// casa, ni escucha nadie, y macOS no tiene nada que preguntar.
    recien_instalada_se_recorre_sin_tocar_descargas,
    || {
        let mut p = con_amule_en_espera();
        p.sin_que("dice algo", |s| s.aviso.is_some());
        for pantalla in Pantalla::TODAS {
            p.rt.update(move |s, _| s.ir_a(pantalla));
            p.sin_que("se usa la red de casa", |s| {
                !s.entorno.motores.red_por_estrenar()
            });
        }
        p.rt.update(|s, _| s.ir_a(Pantalla::Buscar));
        p.mira();
        p.rt.click_by_role("textbox", "Buscar");
        p.rt.paste("M");
        // Los torrents se van preparando, y con eso no se llama al router.
        p.hasta("se preparan", |s| !s.entorno.motores.en_espera());
        p.sin_que("escuchan o se llama al router", |s| {
            s.puertos.is_some() || s.entorno.motores.puerto_escucha().is_some()
        });
        let abiertos = undaload_encierro::puertos::abiertos();
        assert!(
            abiertos.iter().all(|a| a.ip().is_loopback()),
            "{abiertos:?}"
        );
        p.pulsa("abrir-anadir");
        p.sin_que("eD2k arranca antes de bajar nada", |_| arranca_ed2k());
        assert!(p.s().entorno.motores.red_por_estrenar());
        assert!(!casa().join("Downloads/Undaload").exists());
        assert!(p.s().averias.is_empty(), "{:?}", p.s().averias);
        assert!(p.s().disco.is_some(), "se sabe cuánto queda");
    }
);

recorrido!(
    /// La primera descarga crea la carpeta, y ni entonces ni al abrirla otra vez se mira Descargas entera: macOS no tiene
    /// nada que preguntar. Para buscar películas ahí se le pide antes a la persona, como con Documentos.
    la_primera_descarga_crea_la_suya_sin_mirar_descargas_entera,
    || {
        let datos_de = vec![7_u8; 200_000];
        let servidor = Servidor::nuevo(&[("Primero.bin", &datos_de)]);
        let carpeta = casa().join("Downloads/Undaload");
        let mut p = Persona::abre();
        assert!(p.s().preferencias.descargas_por_estrenar && !carpeta.exists());
        p.baja(&servidor.url("Primero.bin"));
        p.hasta("la estrena", |s| !s.preferencias.descargas_por_estrenar);
        p.hasta("acaba", |s| {
            s.filas()
                .first()
                .is_some_and(|f| f.estado == EstadoDescarga::Completada)
        });
        assert!(carpeta.join("Primero.bin").is_file());
        p.hasta("sale en la Biblioteca", |s| s.biblioteca.fichas.len() == 1);
        assert!(p.s().preferencias.red_por_estrenar);
        p.cierra();
        let mut p = Persona::abre();
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        let por_permiso = Cerca::PorPermiso(vec![casa().join("Downloads")]);
        p.hasta("pide permiso para buscar en Descargas", |s| {
            s.biblioteca.cerca == por_permiso
        });
        assert!(!p.s().entorno.motores.carpeta_por_estrenar());
        assert!(p.s().entorno.motores.red_por_estrenar());
    }
);

recorrido!(
    /// eD2k guarda en la carpeta de descargas: se pone en marcha con la primera.
    ed2k_recien_instalada_arranca_con_la_primera_descarga,
    || {
        let mut p = con_amule_en_espera();
        p.baja("ed2k://|file|obra.avi|9|0123456789abcdef0123456789abcdef|/");
        p.hasta("eD2k arranca", |_| arranca_ed2k());
        let suyas = &p.s().preferencias;
        assert!(!suyas.descargas_por_estrenar);
    }
);

recorrido!(
    /// Quien ya comparte algo por eD2k no tiene que hacer nada: arranca al abrir, como siempre.
    ed2k_arranca_solo_si_ya_se_comparte_algo_por_ahi,
    || {
        con_ajustes(|_| ());
        escribir(&casa().join("Downloads/Undaload/eD2k/obra.avi"), b"suya");
        let mut p = abre_con_amule();
        amule_esta_listo(&mut p);
        p.hasta("eD2k arranca", |_| arranca_ed2k());
    }
);

recorrido!(
    /// Lo que se pidió y ningún motor había aceptado todavía se vuelve a pedir.
    lo_que_estaba_entrando_se_vuelve_a_pedir,
    || {
        // Quien lo comparte coge la llamada y no dice nada.
        let callado = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        let suyo = callado.local_addr().expect("dirección");
        let mut p = Persona::abre();
        p.baja(&format!(
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Nadie&x.pe={suyo}"
        ));
        p.hasta("está entrando", |s| s.altas.len() == 1);
        p.cierra();
        let p = Persona::abre();
        assert_eq!(p.s().altas.len(), 1);
    }
);

/// Lo que quedó en la base otro día.
pub(super) fn en_la_base(hacer: impl FnOnce(&Store)) {
    // Una base sin ajustes es la de quien los ha perdido, y eso lo cuenta un cuadro.
    con_ajustes(|_| ());
    hacer(&Store::abrir(&datos().join("undaload.db")).expect("base"));
}

recorrido!(
    /// Lo que se vio, se oyó, se instaló y se estaba haciendo otro día, y lo que va en archivos aparte.
    lo_de_otros_dias_se_lee_al_abrir,
    || {
        en_la_base(|base| {
            let mirada = Mirada {
                obra: "serie:silo".into(),
                descarga: None,
                indice: 0,
                ruta: "Silo.S01E02.mkv".into(),
                titulo: "Silo".into(),
                segundo: 600.0,
                duracion: Some(3_000.0),
                de_audio: false,
                adulta: false,
                cuando: ahora(),
                oculta: false,
            };
            base.guardar_miradas(&[mirada]).expect("mirada");
            base.guardar_como_se_ve("serie:silo", r#"{"velocidad":1.5}"#)
                .expect("cómo se ve");
            base.guardar_estado_de_musica(
                "cola-de-video",
                r#"[{"descarga":null,"ruta":"/no/esta.mkv","titulo":"Luego"}]"#,
            )
            .expect("cola");
            base.guardar_lista(&Lista {
                nombre: "Para correr".into(),
                ..Lista::default()
            })
            .expect("lista");
            base.apuntar_instalada(&Instalada {
                ruta: "/Applications/Prueba.app".into(),
                identificador: "prueba".into(),
                nombre: "Prueba".into(),
                version: None,
                equipo: None,
                descarga: None,
            })
            .expect("instalada");
        });
        con_ajustes(|p| {
            p.por_instalar.insert("esa".into());
            p.lateral = 260.0;
        });
        escribir(&datos().join("avisos.json"), br#"["novedad:x"]"#);
        escribir(&datos().join("momentos.json"), br#"["primera-vez"]"#);
        escribir(
            &datos().join("fuentes.json"),
            format!(
                r#"{{"{}":{{"incomprensibles":9}}}}"#,
                SourceKind::DE_MUESTRA_CON_SERIES.id()
            )
            .as_bytes(),
        );
        escribir(
            &datos().join("ventana.json"),
            br#"{"x":5,"y":6,"ancho":900,"alto":700,"escala":2.0,"maximizada":false,"completa":false}"#,
        );
        std::fs::create_dir_all(datos().join("juegos/uno")).expect("juegos");

        let mut p = Persona::abre();
        let s = p.s();
        assert_eq!(s.avisos.vistos.claves(), ["novedad:x"]);
        assert!(s.chequeo.rota(SourceKind::DE_MUESTRA_CON_SERIES).is_some());
        assert!(s.continuar.miradas.contains_key("serie:silo"));
        assert_eq!(s.instaladas.len(), 1);
        assert!(s.por_instalar.contains("esa"));
        assert!(s.ventana.is_some());
        assert_eq!(s.lateral.width(), 260.0);
        assert!(s.como_se_ve.contains_key("serie:silo"));
        p.hasta("se sabe qué juegos hay", |s| {
            s.juegos_listos.contains("uno")
        });
        p.hasta("se sabe cómo es este Mac", |s| s.equipo.is_some());
        p.hasta("se sabe cuánto queda en el disco", |s| s.disco.is_some());
        p.hasta("sigue la cola", |s| s.cine.detras.cola().len() == 1);
        p.hasta("siguen las listas", |s| {
            s.musica.listas.iter().any(|l| l.nombre == "Para correr")
        });
    }
);

recorrido!(
    /// Con la búsqueda privada puesta, nada sale sin Tor desde el primer momento.
    la_busqueda_privada_sigue_puesta,
    || {
        con_ajustes(|p| p.privada = true);
        let p = Persona::abre();
        assert_ne!(p.s().tor, EstadoTor::Apagada);
    }
);

recorrido!(
    /// Lo que se eligió otro día manda desde que se abre, sin pasar por Ajustes.
    lo_elegido_manda_al_abrir,
    || {
        let lista = casa().join("lista.txt");
        escribir(&lista, b"Prueba:1.2.3.0-1.2.3.255\n");
        let modelo = serde_json::json!({
            "titulo": "Faro", "sitio": "hugging-face", "id": "faro/faro", "revision": null, "opcion": "Q4",
            "partes": [], "programa": "carpeta", "raiz": casa(), "espera": casa(),
        });
        let modelo = serde_json::from_value(modelo).expect("modelo");
        con_ajustes(|p| {
            p.bloqueo = crate::bloqueo::Lista::Archivo(lista);
            (p.bajada_kib, p.subida_kib) = (300, 40);
            p.mejorar = true;
            p.nunca = vec!["*.nfo".to_owned()];
            p.modelos.insert("faro".into(), modelo);
        });
        escribir(
            &datos().join("seguidos.json"),
            br#"{"miradas":{"silo":1700000000}}"#,
        );
        // Lo que dejó a medias otra Undaload que ya no vive.
        let resto = std::env::temp_dir().join("undaload-tele-999999-1");
        escribir(&resto.join("a.mp4"), b"a");

        let mut p = Persona::abre();
        {
            let registro = crate::seguidos::abrir(&p.s().entorno.seguidos);
            assert!(registro.miradas.contains_key("silo") && registro.mejorar);
        }
        assert!(p.s().explorar.bajadas.contains_key("faro"));
        assert_eq!(p.s().nunca_escrito.text, "*.nfo");
        assert!(p.s().biblioteca.miniaturas.lanzador.is_some());
        // Sin él, lo que acaba en otro hilo no se vería hasta mover el ratón.
        assert!(p.s().entorno.despertador().is_some());
        p.hasta("se bloquea lo de la lista", |s| {
            let estado = s.entorno.motores().estado_bloqueo();
            estado.is_some_and(|b| b.entradas == 1)
        });
        p.hasta("no se pasa de lo elegido", |s| {
            let (baja, sube) = s.entorno.motores().limites_efectivos();
            (baja.map(u32::from), sube.map(u32::from)) == (Some(300 << 10), Some(40 << 10))
        });
        // Por ahí le hablan el navegador, el widget y los atajos.
        assert!(datos().join("fuera/canal.json").exists());
        p.hasta("no quedan restos", |_| !resto.exists());
    }
);

recorrido!(
    /// Con la app abierta: lo que baja sale en el widget y en los atajos, y la sección en la que se está queda
    /// guardada aunque la app no llegue a cerrarse bien, como lo que se le dice al asistente.
    lo_de_ahora_se_cuenta_fuera_y_se_guarda_solo,
    || {
        let datos_de = vec![4_u8; 3_000_000];
        let servidor = Servidor::lento(&[("Largo.bin", &datos_de)]);
        let mut p = Persona::abre();
        p.baja(&servidor.url("Largo.bin"));
        let fuera = || std::fs::read_to_string(datos().join("fuera/estado.json"));
        p.hasta("lo cuenta fuera", |_| {
            let estado = fuera().ok().and_then(|e| serde_json::from_str(&e).ok());
            estado.is_some_and(|e: serde_json::Value| e["bajando"] == 1 && e["abierta"] == true)
        });
        p.rt.update(|s, _| s.ir_a(Pantalla::Fuentes));
        p.hasta("queda guardada la sección", |_| {
            let guardadas =
                crate::preferencias::Preferencias::guardadas(&datos().join("ajustes.json"));
            guardadas.is_some_and(|g| g.seccion == Pantalla::Fuentes.id())
        });
        p.rt.update(|s, _| s.ir_a(Pantalla::Asistente));
        p.mira();
        p.rt.click_by_role("textbox", "Mensaje para Undine");
        p.rt.paste("Hola, Undine");
        p.tecla(rune::Key::Enter);
        p.hasta("queda guardado lo dicho", |_| {
            let carpeta = std::fs::read_dir(datos().join("conversaciones"));
            let mut archivos = carpeta.into_iter().flatten().flatten();
            archivos.any(|a| {
                std::fs::read_to_string(a.path()).is_ok_and(|t| t.contains("Hola, Undine"))
            })
        });
    }
);
