//! Pruebas de Explorar: qué se pregunta y a quién, qué se enseña y qué se baja. Sin salir a la red.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use undaload_engines::destinos::{Destino, Programa};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_sources::cuentas::{Clave, Cuenta, Que};
use undaload_sources::explorar::{Archivo, Escrito, Licencia, Pieza};

use super::bajar::Fase;
use super::*;
use crate::escenas;
use crate::state::{Dialogo, Verificacion};

fn tarjeta(sitio: Sitio, id: &str) -> Tarjeta {
    Tarjeta {
        sitio,
        id: id.to_owned(),
        nombre: id.to_owned(),
        autor: "alguien".to_owned(),
        clase: Clase::Chat,
        muestras: vec![Muestra::default(); 5],
        base: None,
        licencia: Licencia::default(),
        condiciones: None,
        bajadas: 0,
        gusta: 0,
        publicado: None,
        millones: None,
        ocupa: None,
        a_ojo: false,
        disparadores: Vec::new(),
        adultos: false,
        revision: None,
        web: String::new(),
    }
}

fn pagina(sitio: Sitio, ids: &[&str], sigue: Sigue) -> Result<Pagina, String> {
    Ok(Pagina {
        tarjetas: ids.iter().map(|id| tarjeta(sitio, id)).collect(),
        sigue,
    })
}

fn mas() -> Sigue {
    Sigue::Desde("/api/models?cursor=x".to_owned())
}

/// Con las cuentas que se diga, y sin que nada salga a la red: el trabajo de fondo no llega a contestar.
fn con_cuenta(s: &mut State, sitio: Sitio) {
    s.preferencias
        .cuentas
        .insert(sitio.id().to_owned(), "ola".to_owned());
    let clave = Clave::nueva("hf_prueba").unwrap();
    s.entorno.cuentas().poner(sitio, clave);
}

fn a_quien(s: &State) -> Vec<Sitio> {
    s.explorar.fuentes.iter().map(|f| f.quien.sitio()).collect()
}

#[test]
fn a_civitai_solo_se_le_pregunta_con_la_cuenta_de_la_persona() {
    let mut s = State::default();
    let f = Filtros {
        clase: Clase::Imagen,
        ..Filtros::default()
    };
    s.explorar.filtros = f.clone();
    let sitios =
        |s: &State| -> Vec<Sitio> { fuentes(s, &f).iter().map(|f| f.quien.sitio()).collect() };
    assert_eq!(sitios(&s), [Sitio::HuggingFace]);
    assert!(falta_civitai(&s));
    con_cuenta(&mut s, Sitio::Civitai);
    assert_eq!(sitios(&s), [Sitio::HuggingFace, Sitio::Civitai]);
    assert!(!falta_civitai(&s));
    // Con la búsqueda privada también: quien pone su cuenta es para usarla.
    s.preferencias.privada = true;
    assert_eq!(sitios(&s), [Sitio::HuggingFace, Sitio::Civitai]);
    s.preferencias.cuentas.clear();
    assert_eq!(sitios(&s), [Sitio::HuggingFace]);
    assert!(falta_civitai(&s));
    // De lo que no tiene no se dice que falte.
    s.explorar.filtros.clase = Clase::Transcribir;
    assert!(!falta_civitai(&s));
}

/// Con su cuenta, lo de Civitai sale entero se vea como se vea lo demás; solo lo tapa el candado.
#[test]
fn lo_de_civitai_sale_entero_sin_mirar_como_se_ve_lo_demas() {
    use crate::adultos::{self, Adultos};
    let mut s = State::default();
    let entero = |s: &mut State| {
        empezar(s);
        s.explorar.filtros.civitai_entero
    };
    assert!(!entero(&mut s), "sin cuenta no hay nada que enseñar");
    con_cuenta(&mut s, Sitio::Civitai);
    let suya = |sitio| {
        let mut t = tarjeta(sitio, "1");
        t.adultos = true;
        t.muestras[1].adulta = true;
        Arc::new(t)
    };
    for modo in Adultos::TODOS {
        adultos::elegir(&mut s, modo);
        for privada in [false, true] {
            s.preferencias.privada = privada;
            assert!(entero(&mut s), "{modo:?}");
            assert!(s.explorar.filtros.deja_pasar(&suya(Sitio::Civitai)));
        }
        let de_los_demas = s.explorar.filtros.deja_pasar(&suya(Sitio::HuggingFace));
        assert_eq!(de_los_demas, modo == Adultos::ConLoDemas, "{modo:?}");
        // En su ficha se ven sin destaparlos.
        abrir_para_escena(&mut s, suya(Sitio::Civitai), Contenido::Llega);
        let a = s.explorar.ficha.as_ref().unwrap();
        assert!(a.se_ensena(&s, 0) && a.se_ensena(&s, 1), "{modo:?}");
        assert!(!a.se_ensena(&s, 9));
    }
    // Lo escrito tiene que valer también entre lo de adultos.
    s.explorar.filtros.texto = "cuentos para niños".to_owned();
    assert!(!entero(&mut s));
    s.explorar.filtros.texto.clear();
    assert!(entero(&mut s));
    s.preferencias.con_candado = true;
    let a = s.explorar.ficha.as_ref().unwrap();
    assert!(!a.se_ensena(&s, 0));
    crate::candado::cerrar(&mut s);
    assert!(s.explorar.ficha.is_none() && !s.explorar.filtros.civitai_entero);
    assert!(!entero(&mut s));
}

/// Lo que se aparta de Civitai se cuenta con números, y en privado ni eso.
#[test]
fn lo_que_se_aparta_se_suma_y_en_privado_no() {
    let mut s = State::default();
    let nuevo = || [("modelos/descripcion".to_owned(), 2)].into();
    sumar_a_la_cuenta(&mut s, nuevo());
    sumar_a_la_cuenta(&mut s, nuevo());
    s.preferencias.privada = true;
    sumar_a_la_cuenta(&mut s, nuevo());
    let dice: Vec<_> = s.preferencias.apartado_de_civitai.into_iter().collect();
    assert_eq!(dice, [("modelos/descripcion".to_owned(), 4)]);
}

/// Un estado a medio preguntar, sin haber lanzado nada.
fn preguntando(sitios: &[Sitio]) -> State {
    let mut s = State::default();
    s.explorar.fuentes = sitios
        .iter()
        .map(|sitio| Fuente {
            quien: match sitio {
                Sitio::HuggingFace => Quien::HuggingFace(0),
                _ => Quien::Civitai,
            },
            sigue: Sigue::Principio,
            fallo: None,
        })
        .collect();
    s.explorar.vuelta = 3;
    s.explorar.trayendo = true;
    s.explorar.empezado = true;
    s
}

fn ids(s: &State) -> Vec<&str> {
    s.explorar.tarjetas.iter().map(|t| t.id.as_str()).collect()
}

#[test]
fn lo_que_llega_se_alterna_sin_repetidos_y_lo_atrasado_no_entra() {
    let mut s = preguntando(&[Sitio::HuggingFace, Sitio::Civitai]);
    let vuelta = |n, a: &[&str], b: &[&str]| {
        Noticia::Vuelta(
            n,
            vec![
                pagina(Sitio::HuggingFace, a, mas()),
                pagina(Sitio::Civitai, b, mas()),
            ],
        )
    };
    recibir(&mut s, vuelta(2, &["viejo"], &[]));
    assert!(ids(&s).is_empty(), "es de otros filtros");
    recibir(&mut s, vuelta(3, &["a", "b"], &["1"]));
    assert_eq!(ids(&s), ["a", "1", "b"]);
    assert!(!s.explorar.trayendo && hay_mas(&s.explorar));
    s.explorar.trayendo = true;
    recibir(&mut s, vuelta(3, &["b", "c"], &["1", "2"]));
    assert_eq!(ids(&s), ["a", "1", "b", "c", "2"]);
    // De cada una se guarda lo que enseña la rejilla.
    assert_eq!(s.explorar.tarjetas[0].muestras.len(), POR_TARJETA);
}

#[test]
fn si_uno_falla_se_ve_lo_del_otro_y_se_dice_cual() {
    let mut s = preguntando(&[Sitio::HuggingFace, Sitio::Civitai]);
    let partes = vec![
        pagina(Sitio::HuggingFace, &["a"], Sigue::Fin),
        Err(consultor::CAIDA.to_owned()),
    ];
    recibir(&mut s, Noticia::Vuelta(3, partes));
    assert_eq!(ids(&s), ["a"]);
    assert_eq!(fallos(&s.explorar), [(Sitio::Civitai, consultor::CAIDA)]);
    // Al que ya no tenía más no se le vuelve a preguntar; al que falló, sí.
    assert!(hay_mas(&s.explorar));
    assert_eq!(s.explorar.fuentes[0].sigue, Sigue::Fin);
    assert_eq!(s.explorar.fuentes[1].sigue, Sigue::Principio);
}

#[test]
fn una_pagina_que_se_queda_en_nada_pide_la_siguiente_y_no_para_siempre() {
    let mut s = preguntando(&[Sitio::HuggingFace]);
    s.explorar.vuelta = 3;
    for i in 1..=EN_BALDE {
        let vacia = vec![pagina(Sitio::HuggingFace, &[], mas())];
        recibir(&mut s, Noticia::Vuelta(3, vacia));
        assert_eq!(s.explorar.trayendo, i < EN_BALDE, "vuelta {i}");
    }
}

#[test]
fn cambiar_de_clase_quita_la_familia_que_no_es_suya() {
    let mut s = State::default();
    s.explorar.filtros.clase = Clase::Imagen;
    s.explorar.filtros.familia = Some("SDXL");
    let antes = s.explorar.vuelta;
    elegir_clase(&mut s, Clase::Lora);
    assert_eq!(s.explorar.filtros.familia, Some("SDXL"));
    elegir_clase(&mut s, Clase::Chat);
    assert_eq!(s.explorar.filtros.familia, None);
    assert_eq!(s.explorar.vuelta, antes + 2);
    // Elegir lo mismo no vuelve a empezar.
    elegir_clase(&mut s, Clase::Chat);
    assert_eq!(s.explorar.vuelta, antes + 2);
}

#[test]
fn una_busqueda_vetada_no_sale_de_aqui() {
    let mut s = State::default();
    s.explorar.palabras = TextEdit::new(crate::consultor::vetada_de_muestra());
    let antes = s.explorar.vuelta;
    por_palabras(&mut s);
    assert_eq!(s.explorar.vuelta, antes);
    assert!(s.explorar.palabras.text.is_empty() && s.explorar.filtros.texto.is_empty());
}

#[test]
fn cerca_del_final_se_piden_mas_y_con_un_fallo_se_espera_a_la_persona() {
    let mut s = State::default();
    s.explorar.poner_para_escena(
        (0..200)
            .map(|i| tarjeta(Sitio::HuggingFace, &i.to_string()))
            .collect(),
    );
    s.explorar
        .muro
        .borrow_mut()
        .poner(200, 860.0, 1.0, true, |_| muro::Forma::Imagen(1.0));
    al_ver(&mut s, 0..2);
    assert!(!s.explorar.cerca);
    let bandas = s.explorar.muro.borrow().bandas();
    al_ver(&mut s, bandas - 2..bandas);
    assert!(s.explorar.cerca);
}

#[test]
fn las_flechas_recorren_el_muro() {
    let mut s = State::default();
    assert_eq!(mover(&mut s, Hacia::Abajo), None);
    s.explorar.poner_para_escena(
        (0..20)
            .map(|i| tarjeta(Sitio::HuggingFace, &i.to_string()))
            .collect(),
    );
    s.explorar
        .muro
        .borrow_mut()
        .poner(20, 860.0, 1.0, true, |_| muro::Forma::Portada);
    assert_eq!(mover(&mut s, Hacia::Abajo), Some(0.0));
    assert_eq!(s.explorar.activa, Some(0));
    mover(&mut s, Hacia::Derecha);
    assert_eq!(s.explorar.activa, Some(1));
    assert_eq!(mover(&mut s, Hacia::Arriba), None);
    assert_eq!(s.explorar.activa, Some(1));
}

#[test]
fn al_encender_la_privada_se_olvida_lo_visto() {
    let mut s = State::default();
    s.explorar
        .poner_para_escena(vec![tarjeta(Sitio::Civitai, "1")]);
    let vuelta = s.explorar.vuelta;
    al_cambiar_de_red(&mut s);
    assert!(s.explorar.tarjetas.is_empty() && !s.explorar.empezado);
    assert_ne!(s.explorar.vuelta, vuelta, "lo que venga de camino no entra");
    assert!(a_quien(&s).is_empty());
}

#[test]
fn lo_que_pide_el_asistente_se_ensena_filtrado_y_no_se_baja_nada() {
    let mut s = State {
        pantalla: Pantalla::Asistente,
        equipo: Some(undaload_brain::assistant::MachineFacts {
            ram_gib: 24.0,
            arm64: true,
            chip: None,
            disk_free_gib: None,
            gpu_cores: None,
            macos: None,
        }),
        ..State::default()
    };
    por_encargo(
        &mut s,
        ParaQue::Transcribir,
        true,
        Some("whisper".to_owned()),
    );
    assert!(crate::vista::en_explorar(&s));
    let f = &s.explorar.filtros;
    assert_eq!((f.clase, f.texto.as_str()), (Clase::Transcribir, "whisper"));
    assert_eq!(f.cabe, Some(Equipo { memoria_gib: 24.0 }));
    assert!(s.explorar.bajadas.is_empty());
    // Lo que la app no busca tampoco se busca por aquí.
    por_encargo(
        &mut s,
        ParaQue::Imagen,
        false,
        Some(crate::consultor::vetada_de_muestra()),
    );
    assert!(s.explorar.filtros.texto.is_empty() && s.explorar.filtros.cabe.is_none());
}

// ------------------------------------------------------------------------------------------- descargas

fn escena(nombre: &str) -> State {
    let mut s = State::default();
    let (_, preparar) = escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .expect("escena");
    preparar(&mut s);
    s
}

fn fila(s: &mut State, id: &str, estado: EstadoDescarga) {
    s.transferencias.retain(|t| t.infohash != id);
    s.transferencias.push(Transferencia {
        infohash: id.to_owned(),
        nombre: "x.gguf".to_owned(),
        progreso: if estado == EstadoDescarga::Completada {
            100.0
        } else {
            50.0
        },
        estado,
        tamano: Some(100),
        motor: EngineKind::Directa,
        velocidad: None,
        restante: None,
        ruta: Some("/tmp/x.gguf".into()),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    });
}

#[test]
fn no_se_pone_en_su_sitio_hasta_que_el_analisis_lo_da_por_bueno() {
    let mut s = escena("modelo-bajando");
    let clave = s.explorar.bajadas.keys().next().unwrap().clone();
    let id = s.explorar.bajadas[&clave].que.ids().next().unwrap();
    let fase = |s: &State| s.explorar.bajadas[&clave].fase.clone();

    fila(&mut s, &id, EstadoDescarga::Descargando);
    bajar::latir(&mut s);
    assert_eq!(fase(&s), Fase::Bajando);
    // Terminada y sin mirar: se espera.
    fila(&mut s, &id, EstadoDescarga::Completada);
    s.verificaciones
        .insert(id.clone(), Verificacion::Analizando);
    bajar::latir(&mut s);
    assert_eq!(fase(&s), Fase::Bajando);
    // Dudosa: no se pone sola.
    let resumen = undaload_engines::verificacion::Resumen {
        analizados: 1,
        dudosos: vec!["x.gguf".into()],
        ..Default::default()
    };
    s.verificaciones
        .insert(id.clone(), Verificacion::Hecha(resumen.clone()));
    bajar::latir(&mut s);
    assert_eq!(fase(&s), Fase::SinGarantias);
    // Con malware no hay nada que decidir.
    s.explorar.bajadas.get_mut(&clave).unwrap().fase = Fase::Bajando;
    let malo = undaload_engines::verificacion::Resumen {
        aislados: vec!["x.gguf".into()],
        dudosos: Vec::new(),
        ..resumen
    };
    s.verificaciones
        .insert(id.clone(), Verificacion::Hecha(malo));
    bajar::latir(&mut s);
    assert!(matches!(fase(&s), Fase::Fallo(_)));
    bajar::poner_igualmente(&mut s, &clave);
    assert!(matches!(fase(&s), Fase::Fallo(_)), "esto no se fuerza");
}

#[test]
fn si_se_quita_de_la_lista_se_deja_de_contar_con_el() {
    let mut s = escena("modelo-bajando");
    let clave = s.explorar.bajadas.keys().next().unwrap().clone();
    bajar::latir(&mut s);
    assert!(s.explorar.bajadas.contains_key(&clave));
    s.transferencias.clear();
    bajar::latir(&mut s);
    assert!(!s.explorar.bajadas.contains_key(&clave));
}

#[test]
fn sin_el_disco_elegido_no_se_baja_nada() {
    let mut s = escena("modelo-sin-disco");
    bajar::pedir(&mut s);
    assert!(s.explorar.bajadas.is_empty() && s.preferencias.modelos.is_empty());
    assert!(s.aviso.as_ref().unwrap().texto.contains("NVME"));
    // Si la persona elige otro sitio, para este se hace lo que diga.
    let otro = Destino {
        programa: Programa::LmStudio,
        raiz: "/Users/ola/.lmstudio/models".into(),
    };
    s.explorar.ficha.as_mut().unwrap().destino = Some(otro.clone());
    assert_eq!(bajar::falta_disco(&s), None);
    assert_eq!(bajar::destino(&s), Some(otro));
}

#[test]
fn lo_que_no_se_puede_bajar_no_se_pide() {
    let mut s = escena("modelo-cerrado");
    bajar::pedir(&mut s);
    assert!(s.explorar.bajadas.is_empty());
    // Sin ficha, tampoco pasa nada.
    s.explorar.ficha = None;
    bajar::pedir(&mut s);
    assert!(s.explorar.bajadas.is_empty());
}

#[test]
fn lo_que_le_falta_a_su_descarga_se_ve_en_la_ficha() {
    let s = escena("modelo-falta-cuenta");
    let b = s.explorar.bajadas.values().next().unwrap();
    let (falta, pagina) = bajar::falta(&s, b).unwrap();
    assert_eq!(falta.que, Que::Condiciones);
    assert!(pagina.is_some());
}

#[test]
fn un_repositorio_pedido_en_buscar_queda_en_su_carpeta() {
    let (mut s, base, _) = mirando("de-buscar", &[]);
    let p = undaload_sources::abierto::Proyecto {
        forja: undaload_sources::SourceKind::HuggingFace,
        id: "ola/Faro-4B".to_owned(),
        autor: "ola".to_owned(),
        nombre: "Faro-4B".to_owned(),
        descripcion: "Modelo de IA (text-generation)".to_owned(),
        estrellas: 0,
        licencia: None,
        lenguaje: None,
        actualizado: None,
        archivado: false,
        web: "https://huggingface.co/ola/Faro-4B".to_owned(),
        rama: "c".repeat(40),
    };
    let archivo = |ruta: &str, pieza| Archivo {
        ruta: ruta.to_owned(),
        url: format!("https://huggingface.co/ola/Faro-4B/resolve/x/{ruta}"),
        tamano: Some(12),
        sha256: (pieza == Pieza::Modelo).then(|| "a".repeat(64)),
        git: (pieza == Pieza::Ajustes).then(|| "b".repeat(40)),
        pieza,
    };
    let o = Opcion {
        nombre: "Completo".to_owned(),
        explicacion: "",
        archivos: vec![
            archivo("model-00001-of-00002.safetensors", Pieza::Modelo),
            archivo("model-00002-of-00002.safetensors", Pieza::Modelo),
            archivo("tokenizer/config.json", Pieza::Ajustes),
        ],
        juntos: true,
        recomendada: true,
        con_codigo: false,
    };
    let raiz = base.join("Modelos");
    bajar::de_la_busqueda(&mut s, &p, &o, raiz.clone());
    // Pedirlo otra vez mientras baja no empieza otro.
    bajar::de_la_busqueda(&mut s, &p, &o, raiz.clone());
    assert_eq!(s.explorar.bajadas.len(), 1);
    let b = s.explorar.bajadas.values().next().unwrap();
    assert_eq!(b.que.ids().count(), 2);
    let guardado = serde_json::to_value(&b.que).unwrap();
    let lugares: Vec<_> = guardado["partes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["lugar"].clone())
        .collect();
    let en = |ruta: &str| serde_json::json!(raiz.join("Faro-4B").join(ruta));
    assert_eq!(
        lugares,
        [
            en("model-00001-of-00002.safetensors"),
            en("model-00002-of-00002.safetensors"),
            en("tokenizer/config.json")
        ]
    );
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn quitar_la_cuenta_deja_de_preguntar_a_civitai() {
    let mut s = State::default();
    con_cuenta(&mut s, Sitio::Civitai);
    s.explorar.filtros.clase = Clase::Lora;
    empezar(&mut s);
    assert!(a_quien(&s).contains(&Sitio::Civitai));
    cuentas::quitar(&mut s, Sitio::Civitai);
    assert!(!a_quien(&s).contains(&Sitio::Civitai));
    assert!(s.entorno.cuentas().clave_de(Sitio::Civitai).is_none());
}

/// Con una cuenta puesta y una descarga suya que falla: la clave no está en nada de lo que escribe la app
/// ni en lo que se le manda al asistente.
#[test]
fn la_clave_no_esta_en_los_datos_de_la_app_ni_en_lo_que_lee_el_asistente() {
    const SECRETA: &str = "hf_NoDebeVerse";
    let (mut s, base, _) = mirando("clave", &[("faro-q4.gguf", 12)]);
    let datos = base.join("datos");
    s.entorno = crate::runtime::Entorno::en(&datos, &base.join("bajadas")).unwrap();
    // Un puerto sin nadie, que hace de Hugging Face: la descarga falla sin salir de aquí.
    let puerto = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|p| p.local_addr())
        .unwrap()
        .port();
    let puestas = s.entorno.cuentas();
    puestas.ensayar(Sitio::HuggingFace, puerto);
    puestas.poner(Sitio::HuggingFace, Clave::nueva(SECRETA).unwrap());
    let cuadro = Dialogo::Cuenta {
        sitio: Sitio::HuggingFace,
        clave: TextEdit::new(SECRETA),
        comprobando: true,
        fallo: None,
    };
    s.dialogo = Some(cuadro);
    let cuenta = Cuenta {
        nombre: "ola-tranquila".to_owned(),
        aviso: None,
    };
    cuentas::recibir(&mut s, Sitio::HuggingFace, Ok(cuenta));

    let motores = s.entorno.motores();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let url = format!("https://127.0.0.1:{puerto}/ola/faro/resolve/x/faro-q4.gguf");
    let id = rt.block_on(async { motores.agregar_directa(&url, None, None) });
    undaload_sistema::diario::anotar("cuentas", format!("{puestas:?} {id:?}"));
    let limite = Instant::now() + Duration::from_secs(20);
    loop {
        s.transferencias = rt.block_on(motores.panorama()).expect("lista").filas;
        let fallo = |t: &Transferencia| t.estado == EstadoDescarga::Error;
        if id.is_err() || s.transferencias.iter().any(fallo) {
            break;
        }
        assert!(Instant::now() < limite, "{:?}", s.transferencias);
        std::thread::sleep(Duration::from_millis(50));
    }
    let filas = s.filas();
    // Todo lo que sabe, no solo lo que se le cuenta en cada pregunta.
    let al_asistente = format!("{:?}", crate::runtime::situacion(&s, &filas));
    assert!(!al_asistente.contains(SECRETA), "{al_asistente}");

    s.entorno.asentar(true);
    let (mut por_mirar, mut mirados) = (vec![base.clone()], Vec::new());
    while let Some(carpeta) = por_mirar.pop() {
        for hay in std::fs::read_dir(carpeta).unwrap().flatten() {
            let ruta = hay.path();
            if ruta.is_dir() {
                por_mirar.push(ruta);
                continue;
            }
            let dentro = std::fs::read(&ruta).unwrap_or_default();
            let clave = SECRETA.as_bytes();
            assert!(!dentro.windows(clave.len()).any(|t| t == clave), "{ruta:?}");
            mirados.push(hay.file_name());
        }
    }
    for esperado in ["ajustes.json", "undaload.db"] {
        assert!(mirados.iter().any(|m| m == esperado), "{mirados:?}");
    }
    let ajustes = std::fs::read_to_string(datos.join("ajustes.json")).unwrap();
    assert!(ajustes.contains("ola-tranquila"));
    drop(s);
    let _ = std::fs::remove_dir_all(&base);
}

/// Una carpeta de LM Studio vacía, y con ella un modelo a la vista con estos archivos. Dentro de cada uno
/// va su nombre: esa es su huella.
fn mirando(nombre: &str, archivos: &[(&str, u64)]) -> (State, PathBuf, Vec<PathBuf>) {
    let base = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let raiz = base.join("lm/models");
    std::fs::create_dir_all(&raiz).unwrap();
    let d = Destino {
        programa: Programa::LmStudio,
        raiz,
    };
    let mut t = tarjeta(Sitio::HuggingFace, "ola/Faro-GGUF");
    t.autor = "ola".to_owned();
    let o = Opcion {
        nombre: "Q4_K_M".to_owned(),
        explicacion: "",
        archivos: archivos
            .iter()
            .map(|(ruta, tamano)| Archivo {
                ruta: (*ruta).to_owned(),
                url: format!("https://huggingface.co/ola/Faro-GGUF/resolve/x/{ruta}"),
                tamano: Some(*tamano),
                sha256: Some(undaload_engines::hash::sha256_bytes(ruta.as_bytes())),
                git: None,
                pieza: if ruta.ends_with(".json") {
                    Pieza::Ajustes
                } else {
                    Pieza::Modelo
                },
            })
            .collect(),
        juntos: false,
        recomendada: true,
        con_codigo: false,
    };
    let lugares = o.archivos.iter().map(|a| d.lugar(&t, &o, a)).collect();
    let mut s = State::default();
    s.explorar.sitios = Some(Sitios {
        destinos: vec![d],
        ..Sitios::default()
    });
    let ficha = Ficha {
        tarjeta: t.clone(),
        descripcion: Escrito::Nada,
        etiquetas: Vec::new(),
        comentarios: None,
        versiones: vec![Version {
            id: "x".to_owned(),
            nombre: "x".to_owned(),
            base: None,
            fecha: None,
            disparadores: Vec::new(),
            novedades: Escrito::Nada,
            muestras: Vec::new(),
            opciones: vec![o],
            cerrada: None,
        }],
    };
    abrir_para_escena(&mut s, Arc::new(t), Contenido::Esta(Box::new(ficha)));
    (s, base, lugares)
}

/// Deja algo ya puesto donde iría cada archivo, y espera a ver cómo acaba.
fn con_algo_en_su_sitio(nombre: &str, archivos: &[(&str, u64)], hay: &[&str]) -> (Fase, State) {
    let (mut s, base, lugares) = mirando(nombre, archivos);
    for (sitio, dentro) in lugares.iter().zip(hay) {
        std::fs::create_dir_all(sitio.parent().unwrap()).unwrap();
        std::fs::write(sitio, dentro).unwrap();
    }
    bajar::pedir(&mut s);
    assert_eq!(
        s.preferencias.modelos.len(),
        1,
        "se recuerda por si se cierra la app"
    );
    let limite = Instant::now() + Duration::from_secs(20);
    let fase = loop {
        bajar::latir(&mut s);
        crate::runtime::poll(&mut s, 0.0, &mut Tx::default());
        let fase = s.explorar.bajadas.values().next().unwrap().fase.clone();
        if matches!(fase, Fase::Listo(_) | Fase::Fallo(_)) {
            break fase;
        }
        assert!(Instant::now() < limite, "{fase:?}");
        std::thread::sleep(Duration::from_millis(10));
    };
    for (sitio, dentro) in lugares.iter().zip(hay) {
        assert_eq!(
            std::fs::read_to_string(sitio).unwrap(),
            *dentro,
            "no se toca"
        );
    }
    assert!(!base.join("lm/.undaload-modelos").exists());
    let _ = std::fs::remove_dir_all(&base);
    (fase, s)
}

/// Lo que su programa ya tiene, entero, no se baja otra vez: se da por puesto y no queda nada por medio.
#[test]
fn lo_que_ya_esta_en_su_sitio_no_se_vuelve_a_bajar() {
    let archivos = [("faro-q4.gguf", 12), ("config.json", 11)];
    let hay = ["faro-q4.gguf", "config.json"];
    let (fase, s) = con_algo_en_su_sitio("poner", &archivos, &hay);
    assert_eq!(fase, Fase::Listo(Programa::LmStudio));
    assert!(s.preferencias.modelos.is_empty());
}

/// Otro archivo con el mismo nombre, y hasta con lo mismo de largo, ni se da por bueno ni se pisa.
#[test]
fn lo_de_la_persona_con_ese_nombre_ni_se_pisa_ni_se_da_por_puesto() {
    let archivos = [("faro-q4.gguf", 12), ("config.json", 11)];
    for (i, hay) in [
        ["OTRO-Q4.GGUF", "config.json"],
        ["faro-q4.gguf", "OTRO00.JSON"],
    ]
    .into_iter()
    .enumerate()
    {
        let (fase, _) = con_algo_en_su_sitio(&format!("ajeno{i}"), &archivos, &hay);
        let Fase::Fallo(motivo) = fase else {
            panic!("{fase:?}");
        };
        assert!(motivo.contains(archivos[i].0), "{motivo}");
    }
    // Si mide otra cosa se sabe antes de bajar nada.
    let (mut s, base, lugares) = mirando("ajeno", &archivos);
    std::fs::create_dir_all(lugares[1].parent().unwrap()).unwrap();
    std::fs::write(&lugares[1], "mis ajustes de siempre").unwrap();
    bajar::pedir(&mut s);
    assert!(s.aviso.as_ref().unwrap().texto.contains("config.json"));
    assert!(s.explorar.bajadas.is_empty() && s.preferencias.modelos.is_empty());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn si_no_cabe_en_el_disco_se_dice_y_no_se_empieza() {
    let (mut s, base, _) = mirando("lleno", &[("faro-q4.gguf", 1 << 60)]);
    bajar::pedir(&mut s);
    let dicho = &s.aviso.as_ref().unwrap().texto;
    assert!(dicho.starts_with("No cabe."), "{dicho}");
    assert!(s.explorar.bajadas.is_empty() && s.preferencias.modelos.is_empty());
    let _ = std::fs::remove_dir_all(&base);
}

/// Un modelo partido no se pone hasta que están todas sus partes, miradas.
#[test]
fn de_un_modelo_en_partes_se_esperan_todas() {
    let partes = [
        ("faro-00001-of-00002.gguf", 100 << 20),
        ("faro-00002-of-00002.gguf", 100 << 20),
    ];
    let (mut s, base, _) = mirando("partes", &partes);
    let clave = bajar::de_prueba(&mut s, Fase::Bajando);
    let ids: Vec<String> = s.explorar.bajadas[&clave].que.ids().collect();
    assert_eq!(ids.len(), 2);
    let limpia = || {
        Verificacion::Hecha(undaload_engines::verificacion::Resumen {
            analizados: 1,
            ..Default::default()
        })
    };
    fila(&mut s, &ids[0], EstadoDescarga::Completada);
    s.verificaciones.insert(ids[0].clone(), limpia());
    fila(&mut s, &ids[1], EstadoDescarga::Descargando);
    bajar::latir(&mut s);
    assert_eq!(s.explorar.bajadas[&clave].fase, Fase::Bajando);
    fila(&mut s, &ids[1], EstadoDescarga::Completada);
    bajar::latir(&mut s);
    assert_eq!(s.explorar.bajadas[&clave].fase, Fase::Bajando, "sin mirar");
    s.verificaciones.insert(ids[1].clone(), limpia());
    bajar::latir(&mut s);
    assert_eq!(s.explorar.bajadas[&clave].fase, Fase::Poniendo);
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo que tardan los fotogramas de un recorrido, en milisegundos.
#[derive(Debug)]
struct Tiempos {
    /// Lo que ha trabajado el hilo, de media: apenas depende de lo ocupado que esté el Mac.
    procesador: f64,
    media: f64,
    p95: f64,
    peor: f64,
}

/// Milisegundos que lleva trabajados este hilo.
fn trabajado() -> f64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `t` es nuestro y vive más que la llamada.
    let fin = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut t) };
    assert_eq!(fin, 0);
    t.tv_sec as f64 * 1e3 + t.tv_nsec as f64 / 1e6
}

/// Baja por un muro de `cuantas` tarjetas, `puntos` en cada fotograma, después de calentar. Dos de cada tres
/// tienen imagen, ya abierta: en la app se abren en otro hilo.
/// Con `cambia`, como si a la vez cambiara algo de la app y hubiera que rehacer la ventana entera.
fn bajando_por_el_muro(cuantas: usize, puntos: f32, cambia: bool) -> Tiempos {
    const CALIENTA: usize = 120;
    /// A 120 por segundo, como la pantalla de un MacBook Pro.
    const FOTOGRAMA: f64 = 1.0 / 120.0;
    const VUELTAS: usize = 240;
    let tarjetas: Vec<Tarjeta> = (0..cuantas)
        .map(|i| {
            let mut t = tarjeta(Sitio::HuggingFace, &format!("ola/m{i}"));
            t.muestras.clear();
            if i % 3 != 0 {
                t.muestras.push(Muestra {
                    mini: format!("https://huggingface.co/ola/m{}/resolve/x/a.png", i % 64),
                    proporcion: Some([0.7, 1.0, 1.3, 1.6][i % 4]),
                    ..Muestra::default()
                });
            }
            t.ocupa = Some(1 << 32);
            t.millones = Some(8_000.0);
            t
        })
        .collect();
    let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::new(true, 2.0));
    let (_, preparar) = escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == "explorar")
        .expect("escena");
    preparar(&mut rt.state);
    let imagen = undaload_reproductor::Imagen {
        ancho: 64,
        alto: 64,
        rgb: vec![120; 64 * 64 * 3],
    };
    for t in tarjetas.iter().take(200) {
        if let Some(m) = t.muestras.first() {
            rt.state
                .caratulas
                .poner_ejemplo_de_muestra(&m.mini, &imagen);
        }
    }
    rt.state.explorar.poner_para_escena(tarjetas);
    let mut tiempos = Vec::with_capacity(VUELTAS);
    let mut procesador = 0.0;
    for i in 0..CALIENTA + VUELTAS {
        rt.wheel(600.0, 500.0, -puntos);
        if cambia {
            rt.invalidate();
        }
        let (desde, antes) = (Instant::now(), trabajado());
        rt.frame(FOTOGRAMA);
        if i >= CALIENTA {
            procesador += trabajado() - antes;
            tiempos.push(desde.elapsed().as_secs_f64() * 1_000.0);
        }
    }
    let media = tiempos.iter().sum::<f64>() / VUELTAS as f64;
    tiempos.sort_unstable_by(f64::total_cmp);
    Tiempos {
        procesador: procesador / VUELTAS as f64,
        media,
        p95: tiempos[VUELTAS * 95 / 100],
        peor: tiempos[VUELTAS - 1],
    }
}

/// Solo se monta lo que se ve. Las cifras se miran con `scripts/medir-explorar.sh`.
#[test]
fn recorrer_diez_mil_tarjetas_cuesta_como_doscientas() {
    let muchas = bajando_por_el_muro(10_000, 900.0, true);
    // En el mismo proceso: con el Mac cargado suben las dos.
    let pocas = bajando_por_el_muro(200, 900.0, true);
    assert!(
        muchas.procesador < pocas.procesador * 3.0,
        "{muchas:?} frente a {pocas:?}"
    );
}

/// La medida de `scripts/medir-explorar.sh`.
#[test]
#[ignore = "mide: solo dice algo en --release y con el Mac libre"]
fn medir_el_muro() {
    for (como, puntos, cambia) in [
        ("quieto", 0.0, false),
        ("normal", 60.0, false),
        ("deprisa", 900.0, false),
        ("normal, y cambia algo", 60.0, true),
        ("deprisa, y cambia algo", 900.0, true),
    ] {
        let t = bajando_por_el_muro(10_000, puntos, cambia);
        println!(
            "MEDIDA\t{como}\t{:.3}\t{:.3}\t{:.3}\t{:.3}",
            t.procesador, t.media, t.p95, t.peor
        );
    }
}

/// Red real, solo Hugging Face y sin cuenta: dos páginas, una ficha y un modelo de 1 MB hasta su sitio.
#[test]
#[ignore = "usa la red"]
fn en_vivo_se_mira_y_se_baja_un_modelo_pequeno() {
    let (mut s, base, _) = mirando("vivo", &[("nada.gguf", 1)]);
    s.entorno = crate::runtime::Entorno::en(&base.join("datos"), &base.join("bajadas")).unwrap();
    let infra = s.entorno.infra();
    let f = Filtros {
        clase: Clase::Transcribir,
        ..Filtros::default()
    };
    let rt = tokio::runtime::Runtime::new().unwrap();
    let pagina = |sigue: &Sigue| {
        let ruta = huggingface::ruta(&f, 0, sigue).expect("hay más");
        let quien = Quien::HuggingFace(0);
        rt.block_on(una(&infra, quien, &ruta, &f, consultor::ahora()))
            .expect("página")
    };
    let primera = pagina(&Sigue::Principio);
    let segunda = pagina(&primera.sigue);
    let ids = |p: &Pagina| -> HashSet<String> { p.tarjetas.iter().map(Tarjeta::clave).collect() };
    println!("{} y {}", primera.tarjetas.len(), segunda.tarjetas.len());
    assert!(!ids(&primera).is_empty() && !ids(&segunda).is_empty());
    assert!(ids(&primera).is_disjoint(&ids(&segunda)));

    let mut t = tarjeta(Sitio::HuggingFace, "ggml-org/test-model-stories260K");
    t.nombre = "test-model-stories260K".to_owned();
    t.autor = "ggml-org".to_owned();
    abrir_para_escena(&mut s, Arc::new(t), Contenido::Llega);
    pedir_ficha(&mut s);
    let limite = Instant::now() + Duration::from_secs(90);
    let vuelta = |s: &mut State, que: &str| {
        crate::runtime::poll(s, 0.0, &mut Tx::default());
        bajar::latir(s);
        assert!(
            Instant::now() < limite,
            "{que}: {:?}",
            s.aviso.as_ref().map(|a| &a.texto)
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    while !matches!(
        s.explorar.ficha.as_ref().unwrap().contenido,
        Contenido::Esta(_)
    ) {
        vuelta(&mut s, "ficha");
    }
    let version = s
        .explorar
        .ficha
        .as_ref()
        .unwrap()
        .version()
        .unwrap()
        .clone();
    let archivo = version.opciones[0].archivos[0].clone();
    assert_eq!(archivo.tamano, Some(1_185_376));
    assert!(archivo.sha256.is_some());
    bajar::pedir(&mut s);
    let clave = s.explorar.bajadas.keys().next().expect("empieza").clone();
    let id = s.explorar.bajadas[&clave].que.ids().next().expect("una");
    let motores = s.entorno.motores();
    loop {
        // La lista la refresca la app abierta; aquí se hace a mano.
        s.transferencias = rt.block_on(motores.panorama()).expect("lista").filas;
        let hecha = s
            .transferencias
            .iter()
            .any(|t| t.infohash == id && t.estado == EstadoDescarga::Completada);
        if hecha {
            // El antivirus no se instala en esta carpeta: sin él no hay visto bueno.
            let resumen = undaload_engines::verificacion::Resumen {
                dudosos: vec!["stories260K-f32.gguf".into()],
                ..Default::default()
            };
            s.verificaciones
                .insert(id.clone(), Verificacion::Hecha(resumen));
        }
        match s.explorar.bajadas[&clave].fase.clone() {
            Fase::Listo(donde) => {
                println!("puesto en {}", donde.nombre());
                break;
            }
            Fase::SinGarantias => bajar::poner_igualmente(&mut s, &clave),
            Fase::Fallo(motivo) => panic!("{motivo}"),
            Fase::Bajando | Fase::Poniendo => {}
        }
        vuelta(&mut s, "bajada");
    }
    let puesto = base.join("lm/models/ggml-org/test-model-stories260K/stories260K-f32.gguf");
    assert_eq!(
        std::fs::metadata(&puesto).expect("en su sitio").len(),
        1_185_376
    );
    let _ = std::fs::remove_dir_all(&base);
}
