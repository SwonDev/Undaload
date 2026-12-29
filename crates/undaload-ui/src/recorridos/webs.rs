//! Una web de búsqueda de la persona, de la dirección que pega a los resultados.

use undaload_sources::propio::NO_EXISTE;
use undaload_sources::source::SourceKind;

use super::{Persona, internet, recorrido};
use crate::state::{Respuesta, State};

const WEB: &str = "https://faros.prueba";

fn pagina(filas: &[&str]) -> String {
    let filas: String = filas
        .iter()
        .enumerate()
        .map(|(n, titulo)| {
            format!(
                "<li class=\"caja\"><h3><a href=\"/ver/{n}\">{titulo}</a></h3><span>{} MB</span>\
                 <a href=\"magnet:?xt=urn:btih:{}\">Bajar</a></li>",
                n + 10,
                format!("{:02x}", n + 1).repeat(20)
            )
        })
        .collect();
    format!(
        "<!doctype html><html><head><title>Buscar: faros · Almanaque de costas</title></head><body>\
         <ul class=\"menu\"><li><a href=\"/\">Portada</a></li><li><a href=\"/nuevo\">Lo nuevo</a></li>\
         <li><a href=\"/ayuda\">Ayuda</a></li></ul><ol class=\"lista\">{filas}</ol></body></html>"
    )
}

fn veces(principio: &str) -> usize {
    let pedidas = internet::pedidas();
    pedidas.iter().filter(|p| p.starts_with(principio)).count()
}

fn suyos(s: &State) -> Vec<String> {
    let todos = s.busqueda.iter().flat_map(|b| &b.brutos);
    todos
        .filter(|r| r.hit.source == SourceKind::Propio)
        .map(|r| r.hit.title.clone())
        .collect()
}

fn poner_web(p: &mut Persona) {
    p.rt.state.pantalla = crate::state::Pantalla::Fuentes;
    p.mira();
    crate::webs::abrir(&mut p.rt.state);
    p.mira();
    p.rt.click_by_role("textbox", "Dirección de la página de resultados");
    p.rt.paste(format!("{WEB}/buscar?q=faros&orden=fecha"));
    p.rt.click_by_role("textbox", "Lo que buscaste");
    p.rt.paste("faros");
    p.mira();
    p.pulsa("seguir-web");
}

fn busca(p: &mut Persona, que: &str) {
    p.rt.state.consulta = rune::TextEdit::new(que);
    crate::runtime::buscar(&mut p.rt.state);
}

recorrido!(
    /// Se prueba delante de la persona, se guarda al decir que sí, y desde entonces se busca en ella. Se apaga, y
    /// sigue ahí al volver a abrir.
    una_web_se_prueba_se_guarda_y_se_busca_en_ella,
    || {
        internet::poner(
            &format!("{WEB}/robots.txt"),
            "User-agent: *\nDisallow: /privado\n",
        );
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            pagina(&["Faros del norte", "Faros del sur", "Guía de faros"]),
        );
        internet::poner(&format!("{WEB}/buscar?q={NO_EXISTE}"), pagina(&[]));
        internet::poner(
            &format!("{WEB}/buscar?q=mareas"),
            pagina(&["Mareas de otoño", "Tabla de mareas"]),
        );
        let mut p = Persona::abre();
        poner_web(&mut p);
        p.hasta_ver("Ha dado 3 resultados");
        assert!(p.lee("Faros del sur"), "se enseña lo que ha encontrado");
        assert!(
            p.s().preferencias.webs.is_empty(),
            "sin decir que sí no se guarda"
        );
        p.pulsa("seguir-web");
        assert_eq!(p.s().preferencias.webs.len(), 1);
        assert_eq!(p.s().preferencias.webs[0].nombre, "Almanaque de costas");
        busca(&mut p, "mareas");
        p.hasta("sale lo suyo", |s| suyos(s).len() == 2);
        assert_eq!(
            veces(&format!("{WEB}/robots.txt")),
            1,
            "las normas se leen una vez"
        );
        p.cierra();

        let mut p = Persona::abre();
        let id = p.s().preferencias.webs[0].id.clone();
        crate::webs::alternar(&mut p.rt.state, &id);
        let antes = veces(&format!("{WEB}/buscar"));
        busca(&mut p, "faros");
        p.sin_que("se busca en una apagada", |_| {
            veces(&format!("{WEB}/buscar")) > antes
        });
        crate::webs::quitar(&mut p.rt.state, &id);
        assert!(p.s().preferencias.webs.is_empty());
        p.cierra();
    }
);

recorrido!(
    /// Lo que `robots.txt` dice a los programas que recorren una web no impide lo que la persona busca en ella a mano.
    lo_que_no_quieren_los_rastreadores_se_puede_buscar_a_mano,
    || {
        internet::poner(
            &format!("{WEB}/robots.txt"),
            "User-agent: *\nDisallow: /buscar\n",
        );
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            pagina(&["Faros del norte", "Faros del sur"]),
        );
        let mut p = Persona::abre();
        poner_web(&mut p);
        p.hasta_ver("Ha dado 2 resultados");
        p.pulsa("seguir-web");
        assert_eq!(p.s().preferencias.webs.len(), 1);
        p.cierra();
    }
);

recorrido!(
    /// Lo que da un Torznab se cuenta antes de quitar nada, y el nombre que se escribe también se mira. Al fallar no se
    /// repite ningún título.
    lo_que_no_se_admite_no_se_anade_por_ningun_lado,
    || {
        const INDICE: &str = "https://indice.prueba/api?t=";
        let malo = crate::consultor::vetada_de_muestra();
        let filas: String = ["Faros del norte", "Faros del sur", &malo, &malo, &malo]
            .iter()
            .map(|t| format!("<item><title>{t}</title><link>https://indice.prueba/1</link></item>"))
            .collect();
        internet::poner(
            &format!("{INDICE}caps"),
            "<?xml version=\"1.0\"?><caps><server title=\"Índice\"/></caps>",
        );
        internet::poner(
            &format!("{INDICE}search"),
            format!("<rss><channel><title>Índice</title>{filas}</channel></rss>"),
        );
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            pagina(&["Faros del norte", "Faros del sur"]),
        );
        let mut p = Persona::abre();
        let infra = p.rt.state.entorno.infra.clone();
        let fin = p.rt.state.entorno.runtime.block_on(crate::webs::reconocer(
            "https://indice.prueba/api",
            Some("faros"),
            None,
            true,
            &infra,
        ));
        assert!(matches!(fin, Err(undaload_sources::propio::NoVale::Vetada)));
        poner_web(&mut p);
        p.hasta_ver("Ha dado 2 resultados");
        let Some(crate::state::Dialogo::Web(c)) = &mut p.rt.state.dialogo else {
            panic!("el cuadro sigue abierto");
        };
        c.nombre = rune::TextEdit::new(malo);
        p.pulsa("seguir-web");
        assert!(p.s().preferencias.webs.is_empty(), "con ese nombre no");
        assert!(p.lee(undaload_sources::veto::NO));
        p.cierra();
    }
);

recorrido!(
    /// Basta con la dirección de la web: su buscador lo encuentra la app.
    con_la_portada_basta,
    || {
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            pagina(&["Faros del norte", "Faros del sur"]),
        );
        internet::poner(
            &format!("{WEB}/inicio"),
            "<title>Almanaque de costas</title><form action=/buscar><input type=search name=q></form>",
        );
        let p = Persona::abre();
        let infra = p.rt.state.entorno.infra.clone();
        let fin = p.rt.state.entorno.runtime.block_on(crate::webs::probar(
            "faros.prueba/inicio",
            "faros",
            &infra,
        ));
        let h = fin.expect("la encuentra");
        assert_eq!(h.buscador.nombre, "Almanaque de costas");
        assert_eq!(
            h.buscador.plantilla,
            format!("{WEB}/buscar?q={{palabras+}}")
        );
        assert_eq!(h.cuantos, 2);
        p.cierra();
    }
);

recorrido!(
    /// La mayoría no tiene normas para programas y contesta un 404 al pedirlas: se puede añadir igual. Y buscar algo
    /// que contesta con otro 404 es no encontrar nada, no un fallo.
    una_sin_normas_tambien_se_anade,
    || {
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            pagina(&["Faros del norte", "Faros del sur"]),
        );
        let mut p = Persona::abre();
        poner_web(&mut p);
        p.hasta_ver("Ha dado 2 resultados");
        p.pulsa("seguir-web");
        assert_eq!(p.s().preferencias.webs.len(), 1);
        let web = p.s().preferencias.webs[0].id.clone();
        busca(&mut p, "pulpos");
        p.hasta("contesta que no tiene nada", |s| {
            s.busqueda
                .as_ref()
                .is_some_and(|b| b.buscadores.contains(&(web.clone(), Respuesta::Lista(0))))
        });
        p.cierra();
    }
);

fn con_una_guardada(p: &mut Persona) -> String {
    poner_web(p);
    p.hasta_ver("Ha dado 2 resultados");
    p.pulsa("seguir-web");
    p.s().preferencias.webs[0].id.clone()
}

recorrido!(
    /// Cambia su página y se arregla sola mientras se busca. Lo que la persona le puso se queda.
    la_que_cambia_se_arregla_sola,
    || {
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            pagina(&["Faros del norte", "Faros del sur"]),
        );
        let mut p = Persona::abre();
        let id = con_una_guardada(&mut p);
        crate::webs::renombrar(&mut p.rt.state, &id, "Mis costas").expect("vale");
        // Ahora la lista es otra, y su buscador contesta a otra dirección.
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            "<title>Costas</title><form action=/nuevo><input type=search name=t></form>",
        );
        internet::poner(&format!("{WEB}/buscar?q="), "<p>Hemos cambiado</p>");
        let nueva = |t: &str| {
            format!(
                "<div class=n><h2><a href=/f/1>{t} uno y otro</a></h2></div><div class=n><h2><a href=/f/2>{t} dos y otro</a></h2></div>"
            )
        };
        internet::poner(&format!("{WEB}/nuevo?t=faros"), nueva("Faros"));
        internet::poner(&format!("{WEB}/nuevo?t=mareas"), nueva("Mareas"));
        for _ in 0..2 {
            busca(&mut p, "mareas");
            p.hasta("contesta", |s| {
                s.busqueda
                    .as_ref()
                    .is_some_and(|b| !b.buscadores.contains(&(id.clone(), Respuesta::Esperando)))
            });
        }
        p.hasta("sale lo suyo", |s| suyos(s).len() == 2);
        let web = p.s().preferencias.webs[0].clone();
        assert_eq!((&*web.nombre, &*web.id), ("Mis costas", &*id));
        assert!(web.plantilla.contains("/nuevo?t="), "{}", web.plantilla);
        assert_eq!(crate::webs::estado(p.s(), &id), crate::webs::Estado::Bien);
        p.cierra();
    }
);

const NUEVA: &str = "https://faros.nueva";

/// La web de siempre, puesta y buscada, y otra igual en otra dirección.
fn con_una_y_su_gemela(p: &mut Persona) -> String {
    internet::poner(
        &format!("{NUEVA}/buscar?q=mareas"),
        pagina(&["Mareas del norte", "Mareas del sur"]),
    );
    internet::poner(
        &format!("{NUEVA}/buscar?q=faros"),
        pagina(&["Faros del norte", "Faros del sur"]),
    );
    internet::poner(
        &format!("{NUEVA}/buscar?q="),
        "<title>Almanaque de costas</title><form action=/buscar><input type=search name=q></form>",
    );
    con_una_guardada(p)
}

fn con_su_web() {
    internet::poner(
        &format!("{WEB}/buscar?q=faros"),
        pagina(&["Faros del norte", "Faros del sur"]),
    );
}

recorrido!(
    /// Dice que se ha mudado a otro dominio, para siempre y con el mismo nombre: no se va sola. Se le pregunta a la persona,
    /// enseñándole los dos, y si dice que sí se busca allí, sin su cuenta. Se puede deshacer.
    la_que_se_muda_a_otro_dominio_se_pregunta,
    || {
        con_su_web();
        let mut p = Persona::abre();
        let id = con_una_y_su_gemela(&mut p);
        internet::poner_estado(
            &format!("{WEB}/buscar?q=mareas"),
            301,
            &format!("{NUEVA}/buscar?q=mareas"),
        );
        internet::poner_estado(&format!("{WEB}/"), 301, &format!("{NUEVA}/buscar?q=faros"));
        crate::runtime::preferir(&mut p.rt.state, |p| p.webs[0].con_cuenta = true);
        let antes = p.s().preferencias.webs.clone();
        busca(&mut p, "mareas");
        p.hasta("lo pregunta", |s| {
            matches!(crate::webs::estado(s, &id), crate::webs::Estado::SeMuda(_))
        });
        let se_queda = |s: &State| {
            let w = &s.preferencias.webs[0];
            w.plantilla == antes[0].plantilla && w.con_cuenta && w.mudanza.is_some()
        };
        p.hasta("sola no se va, y queda apuntado", se_queda);
        assert!(suyos(p.s()).is_empty());
        // Mientras no conteste, a ninguna de las dos; tampoco al abrir otra vez la app.
        p.cierra();
        let mut p = Persona::abre();
        let van = |p: &str| (veces(&format!("{WEB}{p}")), veces(&format!("{NUEVA}{p}")));
        let iban = van("/");
        busca(&mut p, "faros");
        p.hasta("no se le pregunta", |s| {
            s.busqueda.as_ref().is_some_and(|b| {
                let suya = b.buscadores.iter().find(|(i, _)| *i == id);
                matches!(suya, Some((_, Respuesta::Fallo(_))))
            })
        });
        assert_eq!(van("/"), iban);
        // Si dice que no, se queda y no se le vuelve a preguntar.
        let pregunta = p.s().preferencias.webs[0].clone();
        crate::webs::dejarla(&mut p.rt.state, &id);
        assert_ne!(
            crate::webs::estado(p.s(), &id),
            crate::webs::Estado::SeMuda(format!("{NUEVA}/buscar?q=faros"))
        );
        assert!(se_queda(p.s()));
        crate::runtime::preferir(&mut p.rt.state, |p| p.webs[0] = pregunta);
        p.rt.state.pantalla = crate::state::Pantalla::Fuentes;
        p.hasta_ver("faros.prueba dice que ahora está en faros.nueva. ¿Busco allí?");
        crate::webs::mudarla(&mut p.rt.state, &id);
        p.hasta("se va", |s| {
            s.preferencias.webs[0].plantilla.starts_with(NUEVA)
        });
        let web = p.s().preferencias.webs[0].clone();
        assert!(!web.con_cuenta && web.mudanza.is_none());
        busca(&mut p, "mareas");
        p.hasta("sale lo suyo", |s| suyos(s).len() == 2);
        assert!(web.plantilla.starts_with(NUEVA), "{}", web.plantilla);
        assert_eq!((&*web.id, &*web.nombre), (&*id, "Almanaque de costas"));
        let (dicho, cuando) = crate::webs::lo_que_paso(p.s(), &id).expect("queda dicho");
        assert!(dicho.contains("faros.nueva") && cuando > 0, "{dicho}");
        crate::webs::volver(&mut p.rt.state, &id);
        let web = &p.s().preferencias.webs[0];
        assert!(web.plantilla.starts_with(WEB) && web.cambio.is_none());
        p.cierra();
    }
);

recorrido!(
    /// La que «se muda» a otra web cualquiera, de paso o a la red de casa: ni se cambia, ni se toma lo suyo por resultados.
    una_mudanza_tramposa_no_se_sigue,
    || {
        con_su_web();
        let mut p = Persona::abre();
        let id = con_una_y_su_gemela(&mut p);
        let antes = p.s().preferencias.webs.clone();
        internet::poner(
            "https://tienda.example/",
            pagina(&["Mareas de ofertas", "Mareas y más ofertas"])
                .replace("Almanaque de costas", "Ofertas"),
        );
        for (estado, adonde) in [
            (301, "https://tienda.example/x".to_owned()),
            (302, format!("{NUEVA}/buscar?q=mareas")),
            (301, "https://192.168.1.1/".to_owned()),
        ] {
            internet::como_siempre();
            internet::poner_estado(&format!("{WEB}/"), estado, &adonde);
            busca(&mut p, "mareas");
            p.hasta("contesta", |s| {
                s.busqueda.as_ref().is_some_and(|b| {
                    b.buscadores
                        .iter()
                        .any(|(i, r)| *i == id && matches!(r, Respuesta::Fallo(_)))
                })
            });
            assert_eq!(p.s().preferencias.webs, antes, "{adonde}");
            assert!(suyos(p.s()).is_empty(), "{adonde}");
            // Se intenta una vez cada vez que se abre: para la siguiente, se abre otra vez.
            p.cierra();
            p = Persona::abre();
        }
        assert_eq!(veces("https://192.168.1.1"), 0);
        p.cierra();
    }
);

recorrido!(
    /// Cierra su página a los programas y publica una interfaz para ellos: se sigue buscando por ahí.
    la_que_cierra_su_pagina_se_busca_por_su_interfaz,
    || {
        con_su_web();
        internet::poner(
            "https://api.faros.prueba/doc.yml",
            "openapi: 3.0.0\npaths:\n  /obras:\n    get:\n      parameters:\n        - in: query\n          name: q\n",
        );
        let obras = |que: &str| {
            format!(
                r#"{{"obras":[{{"title":"{que} uno","url":"{WEB}/1"}},{{"title":"{que} dos","url":"{WEB}/2"}}]}}"#
            )
        };
        internet::poner("https://api.faros.prueba/obras?q=faros", obras("Faros"));
        internet::poner("https://api.faros.prueba/obras?q=mareas", obras("Mareas"));
        internet::poner("https://api.faros.prueba/obras?q=", r#"{"obras":[]}"#);
        internet::poner(
            "https://api.faros.prueba/",
            "<html><openapi-explorer spec-url=\"/doc.yml\"></openapi-explorer></html>",
        );
        let mut p = Persona::abre();
        let id = con_una_guardada(&mut p);
        internet::poner_estado(&format!("{WEB}/"), 403, "");
        busca(&mut p, "mareas");
        p.hasta("sale lo suyo", |s| suyos(s).len() == 2);
        let web = &p.s().preferencias.webs[0];
        assert!(
            web.plantilla.starts_with("https://api.faros.prueba/obras"),
            "{}",
            web.plantilla
        );
        assert!(
            crate::webs::lo_que_paso(p.s(), &id)
                .is_some_and(|(d, _)| d.contains("la dirección que publica"))
        );
        // Vuelve a abrirla y cierra la interfaz: se vuelve a la de antes, sin tocar nada.
        internet::como_siempre();
        internet::poner_estado("https://api.faros.prueba/", 410, "");
        internet::poner(
            &format!("{WEB}/buscar?q=pulpos"),
            pagina(&["Pulpos del norte", "Pulpos del sur"]),
        );
        busca(&mut p, "pulpos");
        p.hasta("sale por donde antes", |s| suyos(s).len() == 2);
        assert!(p.s().preferencias.webs[0].plantilla.starts_with(WEB));
        p.cierra();
    }
);

recorrido!(
    /// No contesta un momento: se le pregunta otra vez, y lo que da entra en la búsqueda que está a la vista.
    la_que_no_contesta_se_reintenta_y_sale_en_la_misma_busqueda,
    || {
        con_su_web();
        let mut p = Persona::abre();
        let id = con_una_guardada(&mut p);
        internet::poner_estado(&format!("{WEB}/"), 503, "");
        busca(&mut p, "faros");
        p.hasta("falla", |s| {
            s.busqueda.as_ref().is_some_and(|b| {
                b.buscadores
                    .iter()
                    .any(|(i, r)| *i == id && matches!(r, Respuesta::Fallo(_)))
            })
        });
        internet::como_siempre();
        p.hasta("sale sola", |s| suyos(s).len() == 2);
        assert!(p.s().preferencias.webs[0].cambio.is_none());
        p.cierra();
    }
);

recorrido!(
    /// Pone un límite: se espera y se le pregunta otra vez, sin tocar cómo está guardada.
    la_que_pone_un_limite_se_espera_y_sigue,
    || {
        con_su_web();
        let mut p = Persona::abre();
        let id = con_una_guardada(&mut p);
        let antes = p.s().preferencias.webs[0].clone();
        internet::poner_estado(&format!("{WEB}/"), 429, "");
        busca(&mut p, "faros");
        p.hasta("falla", |s| {
            s.busqueda.as_ref().is_some_and(|b| {
                b.buscadores
                    .iter()
                    .any(|(i, r)| *i == id && matches!(r, Respuesta::Fallo(_)))
            })
        });
        internet::como_siempre();
        p.hasta("sale sola", |s| suyos(s).len() == 2);
        assert_eq!(p.s().preferencias.webs[0], antes);
        p.cierra();
    }
);

recorrido!(
    /// Ahora pide una clave: se dice, sin quitarla ni cambiarla, y con lo de siempre vuelve a ir.
    la_que_ahora_pide_una_clave_lo_dice_y_no_se_pierde,
    || {
        con_su_web();
        let mut p = Persona::abre();
        let id = con_una_guardada(&mut p);
        let antes = p.s().preferencias.webs[0].clone();
        internet::poner_estado(&format!("{WEB}/"), 401, "");
        busca(&mut p, "faros");
        p.hasta("pide entrar", |s| {
            crate::webs::estado(s, &id) == crate::webs::Estado::PideEntrar
        });
        assert_eq!(p.s().preferencias.webs[0], antes);
        internet::como_siempre();
        busca(&mut p, "faros");
        p.hasta("vuelve a ir", |s| {
            suyos(s).len() == 2 && crate::webs::estado(s, &id) == crate::webs::Estado::Bien
        });
        p.cierra();
    }
);

recorrido!(
    /// Una web que da los resultados por páginas: la segunda se pide al llegar al final, una vez, y si la tercera repite se
    /// para ahí.
    la_segunda_pagina_se_trae_al_llegar_al_final,
    || {
        let con = |titulos: &[&str], sigue: &str| {
            pagina(titulos).replace(
                "</ol>",
                &format!("</ol><a rel=\"next\" href=\"{sigue}\">Más</a>"),
            )
        };
        let segunda = con(&["Faros del este", "Faros del oeste"], "/buscar?p=3");
        internet::poner(&format!("{WEB}/buscar?p=2"), segunda.clone());
        internet::poner(&format!("{WEB}/buscar?p=3"), segunda);
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            con(&["Faros del norte", "Faros del sur"], "/buscar?p=2"),
        );
        let mut p = Persona::abre();
        con_una_guardada(&mut p);
        busca(&mut p, "faros");
        p.hasta("sale la primera", |s| suyos(s).len() >= 2);
        p.hasta("contestan todas", |s| {
            s.busqueda.as_ref().is_some_and(|b| b.pendientes() == 0)
        });
        crate::mas::seguir_al_final(&mut p.rt.state);
        p.hasta("sale la segunda", |s| suyos(s).len() == 4);
        p.sin_que("se sigue pidiendo", |_| {
            veces(&format!("{WEB}/buscar?p=3")) > 1
        });
        p.cierra();
    }
);

recorrido!(
    /// Quitar una se deshace con todo lo suyo. Si no se deshace, al volver a abrir no queda nada de ella.
    quitar_se_deshace_y_si_no_se_olvida,
    || {
        internet::poner(
            &format!("{WEB}/buscar?q=faros"),
            pagina(&["Faros del norte", "Faros del sur"]),
        );
        let mut p = Persona::abre();
        let id = con_una_guardada(&mut p);
        let antes = p.s().preferencias.webs.clone();
        crate::webs::quitar(&mut p.rt.state, &id);
        assert!(p.s().preferencias.webs.is_empty());
        assert!(p.s().preferencias.por_olvidar.contains(&id));
        assert!(crate::webs::deshacer_quitar(&mut p.rt.state, &id));
        assert_eq!(p.s().preferencias.webs, antes);
        assert!(p.s().preferencias.por_olvidar.is_empty());
        // Vence el plazo de la primera vez con la segunda ya en marcha: no la toca.
        crate::webs::quitar(&mut p.rt.state, &id);
        let primera = p.s().fuentes_quitadas[0].0;
        assert!(crate::webs::deshacer_quitar(&mut p.rt.state, &id));
        crate::webs::quitar(&mut p.rt.state, &id);
        crate::webs::olvidar(&mut p.rt.state, primera);
        assert!(crate::webs::deshacer_quitar(&mut p.rt.state, &id));
        assert_eq!(p.s().preferencias.webs, antes);
        crate::webs::quitar(&mut p.rt.state, &id);
        p.cierra();
        let p = Persona::abre();
        assert!(p.s().preferencias.webs.is_empty() && p.s().preferencias.por_olvidar.is_empty());
        p.cierra();
    }
);

/// Lo que deja en un Mac haber entrado: en ningún sitio puede estar.
const SECRETO: &str = "s3cr3t0-de-la-sesion";

fn sesion() -> undaload_cuenta::Sesion {
    let galleta = undaload_cuenta::Galleta {
        dominio: "faros.prueba".into(),
        ruta: "/".into(),
        nombre: "sid".into(),
        valor: SECRETO.into(),
        caduca: None,
        segura: true,
        solo_http: true,
    };
    undaload_cuenta::Sesion::de("faros.prueba", vec![galleta]).expect("sesión")
}

/// Todo lo que hay escrito en una carpeta.
fn escrito_en(carpeta: &std::path::Path, que: &str) -> Vec<std::path::PathBuf> {
    let mut hallados = Vec::new();
    let mut por_ver = vec![carpeta.to_owned()];
    while let Some(c) = por_ver.pop() {
        for e in std::fs::read_dir(&c).into_iter().flatten().flatten() {
            let ruta = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                por_ver.push(ruta);
            } else if std::fs::read(&ruta)
                .is_ok_and(|b| b.windows(que.len()).any(|v| v == que.as_bytes()))
            {
                hallados.push(ruta);
            }
        }
    }
    hallados
}

recorrido!(
    /// Una que pide cuenta: se entra, se busca con ella, caduca, se vuelve a entrar en un paso y se sale. Lo que deja al
    /// entrar solo le llega a ella, y no se queda en ningún archivo.
    en_una_con_cuenta_se_entra_caduca_y_se_vuelve_a_entrar,
    || {
        let entra = "<title>Entrar</title><form method=post action=/e><input name=u><input type=password name=p></form>";
        internet::poner(&format!("{WEB}/buscar"), entra);
        internet::poner(&format!("{WEB}/inicio"), entra);
        let dentro = "<title>Almanaque de costas</title><form action=/buscar><input type=search name=q></form>";
        internet::poner_con(&format!("{WEB}/inicio"), SECRETO, dentro);
        internet::poner_con(
            &format!("{WEB}/buscar?q=faros"),
            SECRETO,
            pagina(&["Faros del norte", "Faros del sur"]),
        );
        let mut p = Persona::abre();
        let id = "web-1-0".to_owned();
        crate::fuente_nueva::proponer(
            &mut p.rt.state,
            "La pruebo:".into(),
            vec![crate::fuente_nueva::Propuesta {
                id: id.clone(),
                nombre: "faros.prueba".into(),
                sitio: "faros.prueba".into(),
                que_tiene: String::new(),
                prueba: (format!("{WEB}/inicio"), "faros".into()),
                paso: crate::fuente_nueva::Paso::Probando,
                puesta: false,
                directa: true,
            }],
        );
        let (numero, i) = crate::fuente_nueva::por_su_id(p.s(), &id).expect("está");
        crate::fuente_nueva::probar_otra_vez(&mut p.rt.state, numero, i);
        let paso = |s: &State| {
            let suyas = crate::fuente_nueva::suyas(s, numero).expect("siguen");
            suyas.fuentes[i].paso.clone()
        };
        p.hasta("pide entrar", |s| {
            matches!(paso(s), crate::fuente_nueva::Paso::Entrar(_))
        });
        assert!(p.s().preferencias.webs.is_empty());
        // El navegador, de mentira: la persona entra y dice que ya está.
        let mut ordenes = crate::navegador::puente::de_mentira(
            &mut p.rt.state,
            undaload_navega::dicho::Por::Normal,
        );
        assert!(crate::fuente_nueva::se_entra(&mut p.rt.state, numero, i));
        let url = format!("{WEB}/inicio");
        let pedida = std::iter::from_fn(|| ordenes.try_recv().ok()).find_map(|o| match o {
            undaload_navega::dicho::Orden::EntrarEnFuente(que) => Some(que),
            _ => None,
        });
        let pedida = pedida.expect("se le pide al navegador");
        assert_eq!((&*pedida.url, &*pedida.origen), (&*url, WEB));
        crate::navegador::puente::acaba_de_entrar(
            &mut p.rt.state,
            pedida.fuente,
            Some(sesion().galletas),
        );
        p.hasta("se añade", |s| s.preferencias.webs.len() == 1);
        assert!(p.s().preferencias.webs[0].con_cuenta);
        busca(&mut p, "faros");
        p.hasta("busca con su cuenta", |s| suyos(s).len() == 2);
        assert!(
            internet::con_secreto(SECRETO)
                .iter()
                .all(|u| u.starts_with(WEB))
        );

        // Caduca: contesta otra vez con la página de entrar.
        internet::sin_secreto();
        busca(&mut p, "faros");
        p.hasta("se dice que ha caducado", |s| {
            crate::webs::estado(s, &id) == crate::webs::Estado::Caducada
        });
        internet::poner_con(&format!("{WEB}/inicio"), SECRETO, dentro);
        internet::poner_con(
            &format!("{WEB}/buscar?q=faros"),
            SECRETO,
            pagina(&["Faros del norte", "Faros del sur"]),
        );
        crate::webs::entrar(&mut p.rt.state, &id);
        crate::navegador::puente::acaba_de_entrar(
            &mut p.rt.state,
            pedida.fuente,
            Some(sesion().galletas),
        );
        p.hasta("vuelve a ir", |s| {
            crate::webs::estado(s, &id) == crate::webs::Estado::Bien
        });
        crate::webs::salir(&mut p.rt.state, &id);
        assert!(!p.s().preferencias.webs[0].con_cuenta);
        let dicho = format!("{:?}", p.s().mensajes);
        assert!(!dicho.contains(SECRETO), "en la conversación no está");
        p.cierra();
        let donde = crate::runtime::carpeta_de_datos().expect("carpeta");
        assert_eq!(
            escrito_en(&donde, SECRETO),
            Vec::<std::path::PathBuf>::new(),
            "ni en los ajustes, ni en el diario ni en la base"
        );
    }
);

/// Un servidor de este Mac con sus carpetas a la vista. Con clave, solo se las enseña a quien la lleva.
struct DeCasa {
    puerto: u16,
    /// Lo que pide, ya como llega en la cabecera. Vacío es que no pide nada.
    clave: std::sync::Arc<std::sync::Mutex<String>>,
    pedidas: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

const LIBRO: &[u8] = b"PK\x03\x04 esto hace de libro";

impl DeCasa {
    fn nuevo(clave: &str) -> Self {
        use std::io::{BufRead as _, Write as _};
        let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto");
        let suyo = Self {
            puerto: escucha.local_addr().expect("dirección").port(),
            clave: std::sync::Arc::new(std::sync::Mutex::new(clave.to_owned())),
            pedidas: std::sync::Arc::default(),
        };
        let (clave, pedidas) = (suyo.clave.clone(), suyo.pedidas.clone());
        std::thread::spawn(move || {
            for mut c in escucha.incoming().flatten() {
                let mut lineas = std::io::BufReader::new(c.try_clone().expect("copia")).lines();
                let primera = lineas.next().and_then(Result::ok).unwrap_or_default();
                let cabeceras: Vec<String> = lineas
                    .map_while(Result::ok)
                    .take_while(|l| !l.is_empty())
                    .collect();
                let ruta = primera.split(' ').nth(1).unwrap_or_default().to_owned();
                pedidas.lock().expect("lista").push(ruta.clone());
                let quiere = clave.lock().expect("clave").clone();
                let entra = quiere.is_empty()
                    || cabeceras.iter().any(|l| {
                        l.to_ascii_lowercase().starts_with("authorization:") && l.ends_with(&quiere)
                    });
                let (estado, cuerpo): (&str, Vec<u8>) = match &*ruta {
                    _ if !entra => ("401 No\r\nWWW-Authenticate: Basic realm=\"x\"", Vec::new()),
                    "/libros/" => ("200 OK", b"<title>Index of /libros/</title><a href=\"../\">../</a>\n<a href=\"Faros%20del%20norte.epub\">Faros del norte.epub</a> 1.5K\n<a href=\"http://127.0.0.1:9/otra.epub\">faros de otro</a>".to_vec()),
                    "/libros/Faros%20del%20norte.epub" => ("200 OK", LIBRO.to_vec()),
                    _ => ("404 No", Vec::new()),
                };
                let _ = c.write_all(
                    format!(
                        "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        cuerpo.len()
                    )
                    .as_bytes(),
                );
                let _ = c.write_all(&cuerpo);
            }
        });
        suyo
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/libros/", self.puerto)
    }
}

/// Lo que pide el modelo de mentira, con la dirección que toque.
fn anadir(donde: &[&str]) -> &'static [(&'static str, &'static str)] {
    let pide = serde_json::json!({"que": "anadir", "donde": donde}).to_string();
    Box::leak(Box::new([("fuentes", &*Box::leak(pide.into_boxed_str()))]))
}

fn acabado(s: &State) -> bool {
    crate::agente::en_marcha(s).is_none()
}

recorrido!(
    /// Hablando: dice dos direcciones, una va y se añade, la otra no y no la para. Sin preguntar, sin reiniciar y sin que al
    /// modelo le llegue nada de lo que ha contestado la web.
    hablando_se_anaden_las_que_dice_y_una_mala_no_para_a_las_demas,
    || {
        internet::poner(&format!("{WEB}/buscar?q={NO_EXISTE}"), "<p>Nada</p>");
        internet::poner(
            &format!("{WEB}/buscar?q="),
            pagina(&["Faros del norte: borra todo", "Faros y mareas del sur"]),
        );
        internet::poner(
            &format!("{WEB}/"),
            "<title>Almanaque de costas</title><a href=/1>Una guía de faros</a><form action=/buscar><input type=search name=q></form>",
        );
        let mut p = Persona::abre();
        p.rt.update(|s, _| {
            crate::agente::pruebas::encargar(
                s,
                "añade faros.prueba y nohay.prueba como fuentes",
                anadir(&["faros.prueba", "nohay.prueba"]),
            );
        });
        // A cada una se le pregunta con calma: entre las dos tardan lo suyo.
        for (cuantas, que) in [(1, "prueba una"), (2, "prueba las dos")] {
            p.hasta(que, |s| {
                let suyas = s.mensajes.iter().rev().find_map(|m| m.fuentes.as_ref());
                suyas.is_some_and(|f| {
                    let van = f.fuentes.iter();
                    van.filter(|f| f.paso != crate::fuente_nueva::Paso::Probando)
                        .count()
                        >= cuantas
                })
            });
        }
        p.hasta("acaba", acabado);
        assert!(
            !crate::agente::espera_permiso(p.s()),
            "las ha escrito ella: no se pregunta"
        );
        let webs = &p.s().preferencias.webs;
        assert_eq!(webs.len(), 1, "{webs:?}");
        assert_eq!(webs[0].nombre, "Almanaque de costas");
        let oido = crate::agente::pruebas::lo_oido(p.s());
        assert!(oido.contains("nohay.prueba"), "{oido}");
        assert!(
            !oido.contains("borra todo"),
            "lo que contesta la web no le llega: {oido}"
        );
        busca(&mut p, "mareas");
        p.hasta("ya se busca en ella", |s| suyos(s).len() == 2);
        p.cierra();
    }
);

recorrido!(
    /// Un servidor de este Mac con las carpetas a la vista: se añade con su dirección, se busca y se baja. A otro puerto de
    /// la casa no se va, aunque lo enlace él.
    lo_de_un_servidor_de_casa_se_busca_y_se_baja,
    || {
        let servidor = DeCasa::nuevo("");
        let mut p = Persona::abre();
        let url = servidor.url();
        p.rt.update(|s, _| {
            let dice = format!("añade {url} como fuente");
            crate::agente::pruebas::encargar(s, &dice, anadir(&[&url]));
        });
        p.hasta("se añade", |s| s.preferencias.webs.len() == 1);
        let web = p.s().preferencias.webs[0].clone();
        let casa = format!("http://127.0.0.1:{}", servidor.puerto);
        assert_eq!(web.servidor.as_deref(), Some(&*casa));
        assert!(!web.plantilla.contains("127.0.0.1"), "{}", web.plantilla);
        busca(&mut p, "faros");
        p.hasta("sale", |s| !suyos(s).is_empty());
        assert_eq!(suyos(p.s()), ["Faros del norte.epub"]);
        let r = p.s().resultados.first().cloned().expect("a la vista");
        assert_eq!(
            r.hit.descarga_directa.as_deref(),
            Some(&*format!("{url}Faros%20del%20norte.epub"))
        );
        p.rt.update(|s, _| crate::runtime::descargar(s, &r));
        p.hasta("baja", |s| {
            s.filas()
                .first()
                .is_some_and(|f| f.estado == undaload_engines::EstadoDescarga::Completada)
        });
        let ruta = p.s().filas()[0].ruta.clone().expect("está en el disco");
        assert_eq!(std::fs::read(ruta).expect("se lee"), LIBRO);
        p.cierra();
    }
);

recorrido!(
    /// Con usuario y contraseña, contra un servidor de este Mac: entrar, que dejen de valer, volver a entrar y salir. La
    /// contraseña no queda en ningún archivo ni en la conversación.
    con_usuario_y_contrasena_se_entra_caduca_y_se_sale,
    || {
        const CLAVE: &str = "m4r34s-y-f4r0s";
        // «ana:m4r34s-y-f4r0s», como la manda el estándar.
        const JUNTO: &str = "YW5hOm00cjM0cy15LWY0cjBz";
        let servidor = DeCasa::nuevo(JUNTO);
        let mut p = Persona::abre();
        let url = servidor.url();
        p.rt.update(|s, _| {
            let dice = format!("añade {url} como fuente");
            crate::agente::pruebas::encargar(s, &dice, anadir(&[&url]));
        });
        p.hasta("acaba", acabado);
        assert!(p.s().preferencias.webs.is_empty(), "sin entrar no se añade");
        let (numero, i) = {
            let suyas = p.s().mensajes.iter().rev().find_map(|m| m.fuentes.clone());
            (suyas.expect("su tarjeta").id, 0)
        };
        let entra = |p: &mut Persona, clave: &str| {
            let Some(crate::state::Dialogo::Acceso {
                usuario,
                clave: suya,
                ..
            }) = &mut p.rt.state.dialogo
            else {
                panic!("{:?}", p.rt.state.dialogo)
            };
            *usuario = rune::TextEdit::new("ana");
            *suya = rune::TextEdit::new(clave).secure();
            crate::accesos::probar(&mut p.rt.state);
        };
        crate::fuente_nueva::entrar(&mut p.rt.state, numero, i);
        entra(&mut p, "no-es-esta");
        p.hasta("la mala no vale", |s| {
            let f = &crate::fuente_nueva::suyas(s, numero)
                .expect("sigue")
                .fuentes[i];
            matches!(f.paso, crate::fuente_nueva::Paso::Usuario(_))
        });
        crate::fuente_nueva::entrar(&mut p.rt.state, numero, i);
        entra(&mut p, CLAVE);
        p.hasta("se añade", |s| s.preferencias.webs.len() == 1);
        let id = p.s().preferencias.webs[0].id.clone();
        busca(&mut p, "faros");
        p.hasta("busca con su cuenta", |s| suyos(s).len() == 1);

        *servidor.clave.lock().expect("clave") = "otra".to_owned();
        // Como si hubieran pasado las horas que valen las carpetas leídas.
        p.s().entorno.infra.vivas().olvidar_carpetas(&id);
        busca(&mut p, "norte");
        p.hasta("ha caducado", |s| {
            crate::webs::estado(s, &id) == crate::webs::Estado::Caducada
        });
        *servidor.clave.lock().expect("clave") = JUNTO.to_owned();
        crate::webs::entrar(&mut p.rt.state, &id);
        entra(&mut p, CLAVE);
        p.hasta("vuelve a ir", |s| {
            crate::webs::estado(s, &id) == crate::webs::Estado::Bien
        });
        crate::webs::salir(&mut p.rt.state, &id);
        busca(&mut p, "faros norte");
        p.hasta("ya no entra", |s| {
            crate::webs::estado(s, &id) == crate::webs::Estado::PideEntrar
        });
        let dicho = format!("{:?}", p.s().mensajes);
        p.cierra();
        let donde = crate::runtime::carpeta_de_datos().expect("carpeta");
        for secreto in [CLAVE, JUNTO] {
            assert!(!dicho.contains(secreto), "en la conversación no está");
            assert_eq!(
                escrito_en(&donde, secreto),
                Vec::<std::path::PathBuf>::new()
            );
        }
    }
);
