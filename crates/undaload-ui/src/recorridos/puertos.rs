//! A quién se le piden los puertos. El router es de mentira y está en este Mac: abre lo que se le pida y lo apunta.

use rune::PowerEvent;

use super::{Persona, con_ajustes, recorrido};
use crate::state::{Delante, Pantalla};
use crate::{router, runtime};

recorrido!(
    /// Con una VPN elegida, y aunque el Mac salga por otro lado, al router de casa no se le pide nada: ni con el botón de
    /// Ajustes, ni Undine, ni al apagar y encender el ajuste, ni al cambiar de red, ni al pasar las vueltas. Lo que hubiera
    /// abierto se cierra al elegirla, y al quitarla se vuelve a pedir.
    con_una_vpn_al_router_de_casa_no_se_le_pide_nada,
    || {
        con_ajustes(|p| {
            p.seccion = Pantalla::Buscar.id().to_owned();
            // Al quitar la VPN se enciende otra vez, y si falta aMule se baja.
            p.ed2k = false;
        });
        let mut p = Persona::abre();
        let apuntado = p.s().entorno.motores.apuntes_del_router().simular();
        let cuantos = |que: &str| {
            let dichos = apuntado.lock().expect("candado");
            dichos.iter().filter(|d| d.starts_with(que)).count()
        };
        // Los torrents escuchan en cuanto la persona empieza a buscar.
        p.rt.click_by_role("textbox", "Buscar");
        p.rt.paste("M");
        p.hasta("se abren solos", |s| {
            s.abiertos.as_ref().is_some_and(|a| !a.is_empty())
        });
        assert!(cuantos("abre") >= 2, "{apuntado:?}");

        // «lo0» hace de VPN: existe, y no es por donde sale el Mac.
        p.rt.update(|s, _| runtime::elegir_red(s, Some("lo0".to_owned())));
        p.hasta("se cierran", |s| {
            cuantos("cierra") == cuantos("abre") && s.abiertos.as_ref().is_some_and(Vec::is_empty)
        });
        p.hasta("los torrents van por ella", |s| {
            let motores = &s.entorno.motores;
            motores.interfaz_vpn().as_deref() == Some("lo0") && motores.puerto_escucha().is_some()
        });
        let por_ella = |s: &crate::state::State| {
            let dicho = s.puertos.as_ref().and_then(|p| p.delante);
            !s.comprobando_puertos && dicho == Some(Delante::PorOtroLado)
        };
        p.hasta("se dice por qué", por_ella);
        apuntado.lock().expect("candado").clear();

        // El botón de Ajustes y la orden de Undine hacen lo mismo.
        p.rt.update(|s, _| {
            s.puertos = None;
            runtime::abrir_puertos(s);
        });
        p.hasta("el botón acaba", por_ella);
        // El ajuste, apagado y encendido.
        for _ in 0..2 {
            p.rt.update(|s, _| router::alternar(s));
        }
        p.hasta("el ajuste acaba", por_ella);
        // Otra red, y volver del reposo.
        p.rt.notify_network_path_change();
        p.rt.update(|s, tx| {
            crate::red::al_cambiar_la_energia(s, PowerEvent::DidWake { user: true }, tx);
        });
        p.sin_que("se le pide algo", |_| {
            !apuntado.lock().expect("candado").is_empty()
        });

        p.rt.update(|s, _| runtime::elegir_red(s, None));
        p.hasta("al quitarla se vuelven a pedir", |s| {
            cuantos("abre") >= 2 && s.abiertos.as_ref().is_some_and(|a| !a.is_empty())
        });
    }
);

recorrido!(
    /// Otro Mac de la casa tiene el mismo puerto en el router: este se pasa a otro sin que nadie haga nada, sale «Conexión
    /// completa» y al volver a abrir sigue en el nuevo.
    con_otro_mac_en_el_mismo_puerto_este_usa_otro,
    || {
        // Uno libre: con un número fijo, dos tandas a la vez en este Mac se lo quitan.
        let suyo = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .expect("un puerto libre")
            .port();
        con_ajustes(|p| {
            p.seccion = Pantalla::Buscar.id().to_owned();
            p.ed2k = false;
            p.puerto = suyo;
        });
        let mut p = Persona::abre();
        let apuntado = p.s().entorno.motores.apuntes_del_router().simular();
        apuntado
            .lock()
            .expect("candado")
            .push(format!("de otro {suyo}"));
        p.rt.click_by_role("textbox", "Buscar");
        p.rt.paste("M");
        p.hasta("los torrents van por otro", |s| {
            s.preferencias.puerto != suyo && s.puertos.as_ref().is_some_and(|p| p.bien)
        });
        let nuevo = p.s().preferencias.puerto;
        assert_eq!(p.s().entorno.motores.puerto_escucha(), Some(nuevo));
        assert!(p.s().aviso.is_none(), "nadie ha pedido nada");
        assert_eq!(crate::conexion::de(p.s()).texto, "Conexión completa");
        let dichos = apuntado.lock().expect("candado").clone();
        assert!(dichos.contains(&format!("abre {nuevo} TCP")), "{dichos:?}");
        assert!(
            !dichos
                .iter()
                .any(|d| d.starts_with("cierra") && d.contains(&suyo.to_string())),
            "{dichos:?}"
        );
        p.cierra();

        let p = Persona::abre();
        assert_eq!(p.s().preferencias.puerto, nuevo, "se acuerda");
    }
);

recorrido!(
    /// El router dice que todos son de otro aparato: no se manda abrirlos a mano. En cuanto da uno, «Usar otro puerto» se
    /// queda con él.
    si_todos_son_de_otro_se_ofrece_usar_otro_y_no_abrirlos_a_mano,
    || {
        con_ajustes(|p| {
            p.seccion = Pantalla::Buscar.id().to_owned();
            p.ed2k = false;
        });
        let mut p = Persona::abre();
        let apuntado = p.s().entorno.motores.apuntes_del_router().simular();
        apuntado
            .lock()
            .expect("candado")
            .push("de otro todos".to_owned());
        p.rt.click_by_role("textbox", "Buscar");
        p.rt.paste("M");
        p.hasta("no le da ninguno", |s| {
            s.puertos
                .as_ref()
                .is_some_and(|p| p.partes.ocupado.is_some())
        });
        let suyo = p.s().entorno.motores.puerto_escucha();
        assert!(p.lee("Torrents, limitados"), "lo dice el pie");
        p.pulsa("conexion");
        p.hasta_ver("Puedes descargar igual");
        p.hasta_ver("otro aparato de la casa ya usa");
        assert!(!p.lee("a mano"));

        apuntado.lock().expect("candado").clear();
        p.pulsa("arreglar-conexion");
        p.hasta("se queda con otro", |s| {
            !s.comprobando_puertos && s.puertos.as_ref().is_some_and(|p| p.bien)
        });
        let ahora = p.s().entorno.motores.puerto_escucha();
        assert!(ahora.is_some() && ahora != suyo, "{suyo:?} {ahora:?}");
        assert_eq!(ahora, Some(p.s().preferencias.puerto), "se acuerda");
        p.hasta_ver("Conexión completa");
    }
);
