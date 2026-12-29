//! Cincuenta frases como las que dice Undine: ninguna se pasa de tiempo, se corta mal ni suena a error.

use undaload_encierro as _;
use undaload_voz::{Animo, Frase, Idioma, Medida, RITMO, TOPE, perla};

const ESPANOL: [&str; 24] = [
    "¡Hola! ¿Qué te apetece hoy?",
    "¿La quieres en español?",
    "Lo he encontrado.",
    "No lo encuentro.",
    "Ya ha terminado.",
    "¡Cien películas, y todas tuyas!",
    "He encontrado «Metropolis (1927)» en 1080p, que ocupa 6,9 GB y la comparten 412 personas. ¿La descargo?",
    "Descargando tres libros nuevos: van 12 de 40.",
    "Se ha parado porque no queda sitio en el disco.",
    "Hay cuatro copias grandes y dos pequeñas; te recomiendo la primera, que es la que más gente comparte y la que mejor se ve.",
    "¿Quieres que siga buscando a fondo en otras webs, o lo dejamos aquí por hoy?",
    "Vale.",
    "No.",
    "¿Sí?",
    "Mmm…",
    "The Last of Us, temporada 2.",
    "Whisper large-v3 y Qwen: los dos caben en este Mac.",
    "Guarda peli.mkv, luego la vemos.",
    "ñandú, cigüeña, pingüino, güisqui",
    "Extraordinariamente, inconstitucionalmente, otorrinolaringólogo",
    "Recién sacado del agua",
    "¡Que empiece la fiesta!",
    "Listo: la serie está ordenada, convertida para la tele y sin el zip",
    "DVD, BBC, HTTP",
];

const INGLES: [&str; 13] = [
    "Hi, what do you feel like today?",
    "Do you want it in English?",
    "I found it.",
    "I can't find it.",
    "It's finished.",
    "A hundred films, and all yours!",
    "Downloading three new books: 12 of 40 so far.",
    "It stopped because the disk is full, and there is nothing else I can remove without asking you first.",
    "Shall I keep looking?",
    "OK.",
    "Straight through the strengths, thoroughly.",
    "Try another name.",
    "“Metropolis” (1927), 1080p",
];

const CHINO: [&str; 13] = [
    "你好，今天想看什么？",
    "要中文的吗？",
    "找到了。",
    "我没找到。",
    "已经下好了。",
    "一百部电影，都是你的！",
    "正在下载三本新书。",
    "磁盘满了，下载停在一半，没有问过你之前我不会删除任何东西，也不会移动它们。",
    "要我继续找吗？",
    "好。",
    "《大都会》（1927）有四个版本，最大的 6.9 GB。",
    "Undaload 已更新",
    "女儿、旅行、绿色、月亮、圆圈",
];

#[test]
fn ninguna_suena_a_error() {
    let mut cuantas = 0;
    for (idioma, frases) in [
        (Idioma::Espanol, &ESPANOL[..]),
        (Idioma::Ingles, &INGLES[..]),
        (Idioma::Chino, &CHINO[..]),
    ] {
        let voz = perla(idioma).expect("macOS entiende la grabación");
        for (n, texto) in frases.iter().enumerate() {
            for animo in [Animo::Tranquila, Animo::Entusiasmada, Animo::Apenada] {
                let frase = Frase::leer(texto, idioma)
                    .unwrap_or_else(|| panic!("«{texto}» no tiene sílabas"));
                let m = voz.decir(&frase, animo, n as u64 * 7 + 3);
                repasar(texto, &m);
            }
            cuantas += 1;
        }
    }
    assert_eq!(cuantas, 50);
}

fn repasar(texto: &str, m: &[f32]) {
    let dura = m.len() as f32 / RITMO as f32;
    assert!((0.08..=TOPE).contains(&dura), "«{texto}» dura {dura} s");
    assert!(
        m.iter().all(|x| x.is_finite()),
        "«{texto}» trae muestras rotas"
    );
    let pico = m.iter().fold(0.0f32, |p, x| p.max(x.abs()));
    assert!((0.15..0.9).contains(&pico), "«{texto}» llega a {pico}");
    // Empieza y acaba en silencio: si no, chasca.
    let borde = RITMO as usize / 2000;
    let extremos = m[..4]
        .iter()
        .chain(&m[m.len() - 4..])
        .fold(0.0f32, |p, x| p.max(x.abs()));
    assert!(extremos < 0.01, "«{texto}» acaba o empieza en {extremos}");
    // Ningún hueco largo dentro: sonaría a que se ha cortado.
    let suena = |t: &[f32]| t.iter().any(|x| x.abs() > pico * 0.01);
    let huecos: Vec<bool> = m.chunks(borde).map(suena).collect();
    let mayor = huecos.split(|s| *s).map(<[bool]>::len).max().unwrap_or(0) as f32 * 0.5;
    assert!(mayor < 210.0, "«{texto}» se calla {mayor} ms a mitad");
    // Un chasquido es un salto suelto: mucho mayor que lo que se mueve la onda alrededor, y que se oiga.
    let salto: Vec<f32> = m
        .windows(4)
        .map(|v| (v[3] - 3.0 * v[2] + 3.0 * v[1] - v[0]).abs())
        .collect();
    let corriente: Vec<f32> = salto.chunks(480).map(nueve_de_diez).collect();
    for (i, trozo) in salto.chunks(480).enumerate() {
        let mayor = trozo.iter().copied().fold(0.0, f32::max);
        // Con lo de antes y lo de después: una ese o una che empiezan de golpe y son ruido, no un chasquido.
        let cerca = corriente[i.saturating_sub(1)..(i + 2).min(corriente.len())]
            .iter()
            .copied()
            .fold(0.0, f32::max);
        let salta = mayor > (cerca + pico * 1e-3) * 40.0 && mayor > pico * 0.12;
        assert!(!salta, "«{texto}» chasca en {} ms", i * 10);
    }
}

/// Por debajo de lo que queda nueve de cada diez.
fn nueve_de_diez(trozo: &[f32]) -> f32 {
    let mut orden = trozo.to_vec();
    orden.sort_by(f32::total_cmp);
    orden[orden.len() * 9 / 10]
}

#[test]
fn de_un_texto_largo_dice_solo_el_principio() {
    let texto = "Ya está, la he dejado en Descargas. Ahora voy a por la segunda.";
    let leer = |medida| {
        Frase::leer(texto, Idioma::Espanol)
            .expect("hay letras")
            .a_medida(medida)
            .silabas
            .len()
    };
    assert_eq!(leer(Medida::Trozo), 3, "«Ya está»");
    assert_eq!(leer(Medida::Frase), 12);
}
