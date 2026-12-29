//! El navegador de la persona, para que lo use Undine por nuestra extensión. La extensión lo enciende ella en sus opciones, y el
//! recadero se queda entonces esperando aquí a que haya algo que mirar o que tocar. Qué se puede hacer con una página lo decide
//! `undaload_brain::agente::ventana`, como en cualquier otra app: por aquí solo van y vienen los recados.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::oneshot;
use undaload_brain::agente::ventana::{Control, NO, Papel, SI, Tecla, Toque, Ventana};

use super::Respuesta;

/// Lo que se espera a que la página conteste.
const PLAZO: Duration = Duration::from_secs(20);
/// Sin volver a preguntar en este rato, el navegador se ha cerrado o ella lo ha apagado.
const SIGUE_AHI: Duration = Duration::from_secs(30);

/// La puerta de cada navegador, por el identificador de su app.
pub(crate) type Puertas = HashMap<String, Arc<Puerta>>;

/// Por donde se habla con un navegador.
#[derive(Debug, Default)]
pub(crate) struct Puerta(Mutex<Dentro>);

#[derive(Debug, Default)]
struct Dentro {
    /// El recadero, esperando a que haya algo.
    espera: Option<oneshot::Sender<Respuesta>>,
    /// Lo que se le va a dar en cuanto pregunte.
    por_dar: Option<Value>,
    /// Quién quiere la contestación, y de qué recado.
    contesta: Option<(u64, oneshot::Sender<Value>)>,
    recado: u64,
    visto: Option<Instant>,
}

impl Puerta {
    fn dentro(&self) -> std::sync::MutexGuard<'_, Dentro> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// El recadero pregunta si hay algo, y trae lo que se le pidió la vez anterior.
    pub(super) fn pregunta(&self, trae: Option<Value>, vuelta: oneshot::Sender<Respuesta>) {
        let mut d = self.dentro();
        d.visto = Some(Instant::now());
        if let Some(trae) = trae
            && let Some((recado, quien)) = d.contesta.take()
        {
            // Lo que llegue de uno que ya se dejó no es de este.
            if trae["recado"] == json!(recado) {
                let _ = quien.send(trae);
            } else {
                d.contesta = Some((recado, quien));
            }
        }
        match d.por_dar.take() {
            Some(pide) => {
                let _ = vuelta.send(Respuesta::con_recado(pide));
            }
            None => d.espera = Some(vuelta),
        }
    }

    /// ¿Está el navegador al otro lado?
    pub(crate) fn abierta(&self) -> bool {
        self.dentro().visto.is_some_and(|v| v.elapsed() < SIGUE_AHI)
    }

    /// Le pide algo y espera lo que conteste. Nada, si no contesta o no ha podido.
    async fn pedir(&self, mut pide: Value) -> Option<Value> {
        let (quien, oye) = oneshot::channel();
        {
            let mut d = self.dentro();
            d.recado += 1;
            pide["recado"] = json!(d.recado);
            d.contesta = Some((d.recado, quien));
            let espera = d.espera.take().filter(|e| !e.is_closed());
            let dado = match espera {
                Some(e) => e.send(Respuesta::con_recado(pide.clone())).is_ok(),
                None => false,
            };
            d.por_dar = (!dado).then_some(pide);
        }
        let trae = tokio::time::timeout(PLAZO, oye).await.ok()?.ok()?;
        (trae["bien"] == json!(true)).then_some(trae)
    }

    /// Abre esa dirección en una pestaña nueva, sin ponerla delante.
    pub(crate) async fn abrir(&self, direccion: &str) -> bool {
        let pide = json!({"que": "abrir", "direccion": direccion});
        self.pedir(pide).await.is_some()
    }

    /// La página, como una ventana cualquiera.
    pub(crate) async fn leer(&self, paquete: &str) -> Option<Ventana> {
        let dicho = self.pedir(json!({"que": "leer"})).await?;
        entender(&dicho, paquete)
    }

    /// Hace un toque que ya está permitido. Falso, si no se ha tocado nada.
    pub(crate) async fn tocar(&self, sobre: Option<&Control>, toque: &Toque) -> bool {
        let Some(pide) = pedido(sobre, toque) else {
            return false;
        };
        self.pedir(pide).await.is_some()
    }
}

/// Lo que manda la extensión. Lo que no se entienda no entra, y lo que falte cuenta como una lectura que no vale.
fn entender(dicho: &Value, paquete: &str) -> Option<Ventana> {
    let vez = dicho["vez"].as_u64()?;
    let texto = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let direccion = texto(&dicho["direccion"]);
    let mut controles = vec![Control {
        rotulo: direccion,
        ..suelto(Papel::Letrero)
    }];
    for (n, c) in dicho["controles"].as_array()?.iter().enumerate() {
        let papel = match c["papel"].as_str()? {
            "letrero" => Papel::Letrero,
            "boton" => Papel::Boton,
            "enlace" => Papel::Enlace,
            "interruptor" => Papel::Interruptor,
            "pestana" => Papel::Pestana,
            "lista" => Papel::Lista,
            "regulador" => Papel::Regulador,
            "texto" => Papel::Texto,
            "parrafo" => Papel::Parrafo,
            "secreto" => Papel::Secreto,
            _ => Papel::Otro,
        };
        let secreto = papel == Papel::Secreto;
        let valor = match texto(&c["valor"]) {
            _ if secreto => String::new(),
            v if v == "sí" => SI.to_owned(),
            v if v == "no" && matches!(papel, Papel::Interruptor | Papel::Pestana) => NO.to_owned(),
            v => v,
        };
        controles.push(Control {
            senal: format!("{vez}:{n}"),
            rotulo: if secreto {
                String::new()
            } else {
                texto(&c["rotulo"])
            },
            valor,
            activo: c["activo"].as_bool().unwrap_or(true),
            ..suelto(papel)
        });
    }
    Some(Ventana {
        proceso: 0,
        numero: dicho["pestana"].as_u64()?,
        de: Some(paquete.to_owned()),
        titulo: texto(&dicho["titulo"]),
        controles,
        menus: Vec::new(),
        pide_clave: false,
        a_medias: dicho["aMedias"] == json!(true),
        desplaza: None,
    })
}

fn suelto(papel: Papel) -> Control {
    Control {
        junto: String::new(),
        senal: String::new(),
        papel,
        rotulo: String::new(),
        valor: String::new(),
        abre: None,
        en_web: true,
        elegido: false,
        activo: true,
    }
}

/// Lo que se le dice a la extensión para un toque. Los menús y los atajos del navegador no son de la página.
fn pedido(sobre: Option<&Control>, toque: &Toque) -> Option<Value> {
    let en = |cual: &str, texto: Option<&str>| {
        let (vez, n) = sobre?.senal.split_once(':')?;
        let (vez, n): (u64, usize) = (vez.parse().ok()?, n.parse().ok()?);
        Some(json!({"que": "tocar", "vez": vez, "n": n, "toque": cual, "texto": texto}))
    };
    match toque {
        Toque::Pulsar | Toque::Abrir => en("pulsar", None),
        Toque::Poner(t) => en("poner", Some(t)),
        Toque::Escribir(t) => en("escribir", Some(t)),
        Toque::Tecla(Tecla { con, cual }) if con.is_empty() && cual == "return" => {
            en("intro", None)
        }
        Toque::Abajo => Some(json!({"que": "tocar", "toque": "abajo"})),
        Toque::Arriba => Some(json!({"que": "tocar", "toque": "arriba"})),
        Toque::Tecla(_) | Toque::Menu(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leida() -> Value {
        json!({"bien": true, "vez": 3, "pestana": 12, "titulo": "Biblioteca", "direccion": "https://b.example/",
        "controles": [
            {"papel": "letrero", "rotulo": "Abierta de 9 a 14"},
            {"papel": "texto", "rotulo": "Buscar", "valor": "", "activo": true},
            {"papel": "secreto", "rotulo": "Contraseña", "valor": "abc123"},
            {"papel": "interruptor", "rotulo": "Noticias", "valor": "no"},
        ]})
    }

    #[test]
    fn una_pagina_se_lee_como_una_ventana_y_la_contrasena_no_pasa() {
        let v = entender(&leida(), "com.brave.Browser").expect("se entiende");
        assert_eq!((v.numero, v.titulo.as_str()), (12, "Biblioteca"));
        assert_eq!(v.controles[0].rotulo, "https://b.example/");
        let secreto = &v.controles[3];
        assert_eq!(secreto.papel, Papel::Secreto);
        assert_eq!((secreto.rotulo.as_str(), secreto.valor.as_str()), ("", ""));
        assert_eq!(v.controles[4].valor, NO);
        let pide = pedido(Some(&v.controles[2]), &Toque::Poner("faro".into())).expect("se puede");
        assert_eq!((&pide["vez"], &pide["n"]), (&json!(3), &json!(1)));
        assert!(pedido(None, &Toque::Pulsar).is_none());
        for mal in [
            json!({}),
            json!({"vez": 1, "controles": []}),
            json!({"vez": 1, "pestana": 1}),
        ] {
            assert!(entender(&mal, "x").is_none(), "{mal}");
        }
    }

    #[tokio::test]
    async fn un_recado_va_vuelve_y_uno_de_antes_no_cuenta() {
        let puerta = Arc::new(Puerta::default());
        assert!(!puerta.abierta());
        // El recadero ya estaba esperando.
        let (vuelta, oye) = oneshot::channel();
        puerta.pregunta(None, vuelta);
        assert!(puerta.abierta());
        let suya = Arc::clone(&puerta);
        let hilo = tokio::spawn(async move { suya.leer("com.brave.Browser").await });
        let pide = oye.await.expect("recado").pide.expect("algo que hacer");
        assert_eq!(pide["que"], "leer");
        let trae = |recado: Value| {
            let mut t = leida();
            t["recado"] = recado;
            t
        };
        puerta.pregunta(Some(trae(json!(99))), oneshot::channel().0);
        assert!(!hilo.is_finished(), "es de otro");
        puerta.pregunta(Some(trae(pide["recado"].clone())), oneshot::channel().0);
        assert!(hilo.await.expect("acaba").is_some());
    }
}
