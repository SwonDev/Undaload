//! Ninguna función que recibe el estado de la ventana escribe en el disco: lo manda a la cola o a otro hilo. Lo que pasa en
//! una vuelta lo vigila `undaload_sistema::ventana`; esto mira también lo que hace un botón.

use std::path::Path;

/// Lo que escribe, o espera a que otro escriba.
const ESCRIBEN: [&str; 18] = [
    "guardado::guardar(",
    "guardado::guardar_con_anterior(",
    "fs::write(",
    "fs::rename(",
    "fs::copy(",
    "fs::hard_link(",
    "fs::remove_file(",
    "fs::remove_dir(",
    "fs::remove_dir_all(",
    "fs::create_dir(",
    "fs::create_dir_all(",
    "File::create(",
    "OpenOptions::new(",
    ".guardar_ya(",
    // La base también espera al disco.
    ".store().guardar_",
    ".store().crear_",
    ".store().poner_",
    ".store().quitar",
];

/// Lo que se les da a estas se hace en otro hilo.
const APARTE: [&str; 14] = [
    "en_fila(",
    "en_fila_y(",
    "tras_guardar(",
    "spawn_blocking(",
    "spawn(",
    "lanzar(",
    "en_fondo(",
    "con_analizador(",
    // Lo de la Biblioteca se escribe por detrás, con los motores que se le dan.
    "cambios::escribir(",
    "cambios::escribir_obra(",
    "|motores: &EngineManager| {",
    // Un visor lo mira fuera y avisa.
    "avisar(",
    // Se escribe donde ha dicho la persona, después de cerrar su cuadro.
    "guardar_donde_diga(",
    // La actualización copia los datos en su hilo.
    "encargarse(",
];

/// Las que pueden, y por qué.
const PUEDEN: [(&str, &str, &str); 2] = [
    (
        "al_dia.rs",
        "encargarse",
        "lo que copia los datos se lo lleva quien pone la versión nueva",
    ),
    (
        "musica.rs",
        "apuntar_sitio",
        "solo espera cuando la app se cierra",
    ),
];

/// El texto sin comentarios ni lo que va entre comillas, letra por letra en el mismo sitio.
fn sin_dichos(texto: &str) -> Vec<char> {
    let mut sale: Vec<char> = texto.chars().collect();
    let (mut i, n) = (0, sale.len());
    let borrar = |sale: &mut Vec<char>, desde: usize, hasta: usize| {
        for c in &mut sale[desde..hasta] {
            if *c != '\n' {
                *c = ' ';
            }
        }
    };
    while i < n {
        match sale[i] {
            '/' if sale.get(i + 1) == Some(&'/') => {
                let fin = (i..n).find(|j| sale[*j] == '\n').unwrap_or(n);
                borrar(&mut sale, i, fin);
                i = fin;
            }
            '"' => {
                let mut fin = i + 1;
                while fin < n && sale[fin] != '"' {
                    fin += if sale[fin] == '\\' { 2 } else { 1 };
                }
                borrar(&mut sale, i + 1, fin.min(n));
                i = fin + 1;
            }
            // Una llave o un paréntesis suelto entre comillas simples.
            '\'' if sale.get(i + 2) == Some(&'\'') => {
                borrar(&mut sale, i + 1, i + 2);
                i += 3;
            }
            _ => i += 1,
        }
    }
    sale
}

/// Dónde se cierra lo que se abre en `desde`.
fn cierra(texto: &[char], desde: usize) -> usize {
    let abre = texto[desde];
    let cierra = if abre == '(' { ')' } else { '}' };
    let mut hondo = 0_usize;
    for (i, c) in texto.iter().enumerate().skip(desde) {
        if *c == abre {
            hondo += 1;
        } else if *c == cierra {
            hondo -= 1;
            if hondo == 0 {
                return i;
            }
        }
    }
    texto.len() - 1
}

/// Cada función que recibe el estado: cómo se llama, dónde empieza lo que hace y qué hace.
fn con_el_estado(texto: &[char]) -> Vec<(String, usize, &[char])> {
    let mut hay = Vec::new();
    let mut i = 0;
    while let Some(fn_) = (i..texto.len().saturating_sub(3)).find(|j| {
        texto[*j..].starts_with(&['f', 'n', ' ']) && (*j == 0 || !texto[*j - 1].is_alphanumeric())
    }) {
        i = fn_ + 3;
        let Some(abre) = (i..texto.len()).find(|j| matches!(texto[*j], '(' | '{' | ';')) else {
            break;
        };
        if texto[abre] != '(' {
            continue;
        }
        let nombre: String = texto[i..abre].iter().collect();
        let acaba = cierra(texto, abre);
        let recibe: String = texto[abre..=acaba].iter().collect();
        let Some(cuerpo) = (acaba..texto.len()).find(|j| matches!(texto[*j], '{' | ';')) else {
            break;
        };
        if texto[cuerpo] == '{' && (recibe.contains("&mut State") || recibe.contains("&State")) {
            let nombre = nombre.split('<').next().unwrap_or_default().to_owned();
            hay.push((nombre, cuerpo, &texto[cuerpo..=cierra(texto, cuerpo)]));
        }
    }
    hay
}

/// Lo que escribe sin salir de este hilo, con su sitio dentro de `cuerpo`.
fn escribe_aqui(cuerpo: &[char]) -> Vec<(usize, &'static str)> {
    // Una llamada puede seguir en el renglón de abajo.
    let empieza = |mut i: usize, que: &str| {
        if cuerpo[i].is_whitespace() {
            return false;
        }
        que.chars().all(|c| {
            if c == '.' {
                while cuerpo.get(i).is_some_and(|c| c.is_whitespace()) {
                    i += 1;
                }
            }
            i += 1;
            cuerpo.get(i - 1) == Some(&c)
        })
    };
    let mut hay = Vec::new();
    let mut i = 0;
    while i < cuerpo.len() {
        let suelta = i == 0 || !(cuerpo[i - 1].is_alphanumeric() || cuerpo[i - 1] == '_');
        if let Some(que) = APARTE.iter().find(|a| suelta && empieza(i, a)) {
            i = cierra(cuerpo, i + que.chars().count() - 1);
        } else if let Some(que) = ESCRIBEN.iter().find(|e| empieza(i, e)) {
            hay.push((i, *que));
        }
        i += 1;
    }
    hay
}

fn mirar(carpeta: &Path, raiz: &Path, malos: &mut Vec<String>, vistas: &mut usize) {
    for entrada in std::fs::read_dir(carpeta).expect("fuentes").flatten() {
        let ruta = entrada.path();
        let suyo = ruta
            .strip_prefix(raiz)
            .expect("dentro")
            .display()
            .to_string();
        if ["prueba", "tests", "recorridos", "escenas", "medida"]
            .iter()
            .any(|p| suyo.contains(p))
        {
            continue;
        }
        if ruta.is_dir() {
            mirar(&ruta, raiz, malos, vistas);
            continue;
        }
        if ruta.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let texto = std::fs::read_to_string(&ruta).expect("fuente");
        // Lo que va solo en las pruebas está al final.
        let texto = texto
            .split("\n#[cfg(test)]\nmod ")
            .next()
            .unwrap_or_default();
        let texto = sin_dichos(texto);
        for (nombre, donde, cuerpo) in con_el_estado(&texto) {
            *vistas += 1;
            if PUEDEN.iter().any(|(a, f, _)| *a == suyo && *f == nombre) {
                continue;
            }
            for (i, que) in escribe_aqui(cuerpo) {
                let linea = texto[..donde + i].iter().filter(|c| **c == '\n').count() + 1;
                malos.push(format!("{suyo}:{linea} {nombre}: {que}…)"));
            }
        }
    }
}

#[test]
fn ninguna_escritura_pasa_por_la_ventana() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut malos, mut vistas) = (Vec::new(), 0);
    mirar(&raiz, &raiz, &mut malos, &mut vistas);
    assert!(vistas > 2_000, "se leen mal: {vistas}");
    assert!(
        malos.is_empty(),
        "la ventana espera al disco. Mándalo con `s.entorno.en_fila` o, si hay que seguir después, con `en_fila_y`:\n{}",
        malos.join("\n")
    );
}

#[test]
fn se_distingue_lo_que_va_a_otro_hilo() {
    let de = |cuerpo: &str| {
        let texto = sin_dichos(&format!("fn una(s: &mut State) {{ {cuerpo} }}"));
        let hay = con_el_estado(&texto);
        assert_eq!(hay.len(), 1);
        escribe_aqui(hay[0].2).len()
    };
    assert_eq!(de("std::fs::write(a, b);"), 1);
    assert_eq!(
        de("s.entorno.en_fila(move || { std::fs::write(a, b); });"),
        0
    );
    assert_eq!(
        de("s.entorno.en_fila(move || otra()); std::fs::remove_file(a);"),
        1
    );
    assert_eq!(de(r#"decir("std::fs::write("); // fs::write("#), 0);
    assert_eq!(de("motores\n    .store()\n    .guardar_recibo(id);"), 1);
    let sin_estado = sin_dichos("fn otra(a: &Path) { std::fs::write(a, b); }");
    assert!(con_el_estado(&sin_estado).is_empty());
}
