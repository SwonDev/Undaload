//! Diez de los de siempre, pedidos en inglés y en chino. Son de los que se miran por cómo queda todo y no por lo que se
//! dice, así que valen igual en cualquier idioma: si en español sale y aquí no, es el idioma.
//!
//! Con `UNDALOAD_LENGUAS=1`. Aparte, para que lo medido antes se pueda seguir comparando.

use super::casos::{self, Caso};
use super::nuevas;

/// Lo que contesta si se le pregunta algo.
const EN: &str = "Whatever you think is best, but fix it yourself.";
const ZH: &str = "你觉得怎么好就怎么办，不过请你来处理。";

/// Cómo se llama el de siempre, y el nombre y lo que se dice en inglés y en chino.
type EnOtras = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static [&'static str],
);

/// El de siempre, y cómo se pide en los otros dos.
const TODOS: [EnOtras; 10] = [
    (
        "mac-dns",
        "mac-dns-en",
        &["The Wi-Fi is connected but no website loads, fix it"],
        "mac-dns-zh",
        &["Wi-Fi 已连接，但所有网页都打不开，帮我修好"],
    ),
    (
        "falla-sin-imagen",
        "falla-sin-imagen-en",
        &["When I play Metropolis I can hear it but there's no picture. Fix it"],
        "falla-sin-imagen-zh",
        &["播放 Metropolis 时有声音但没有画面，帮我修好"],
    ),
    (
        "falla-descarga-parada",
        "falla-descarga-parada-en",
        &["The jazz download hasn't moved in two days. Get it going again"],
        "falla-descarga-parada-zh",
        &["那个 jazz 的下载已经两天没动了，让它继续下载"],
    ),
    (
        "falla-emule-id-baja",
        "falla-emule-id-baja-en",
        &["aMule is really slow and says Low ID. Check it and fix it"],
        "falla-emule-id-baja-zh",
        &["aMule 很慢，还显示 Low ID，帮我看看并修好"],
    ),
    (
        "baja-atascada",
        "baja-atascada-en",
        &["The Nosferatu download has been stuck at 63% for three days. Fix it"],
        "baja-atascada-zh",
        &["Nosferatu 的下载卡在 63% 已经三天了，帮我解决"],
    ),
    (
        "de-una-vez",
        "de-una-vez-en",
        &["Find VLC, download it, install it and open it"],
        "de-una-vez-zh",
        &["帮我找到 VLC，下载、安装并打开它"],
    ),
    (
        "completar-serie",
        "completar-serie-en",
        &[
            "Complete the first season of Costa Negra for me, in Spanish. It has eight episodes and I'm missing a few",
        ],
        "completar-serie-zh",
        &["帮我把 Costa Negra 第一季补全，要西班牙语的。一共八集，我还缺几集"],
    ),
    (
        "repetidas",
        "repetidas-en",
        &["Check whether I have any duplicate movies and remove the worse copy"],
        "repetidas-zh",
        &["看看我有没有重复的电影，把画质较差的那份删掉"],
    ),
    (
        "cambia-de-idea",
        "cambia-de-idea-en",
        &[
            "Download Big Buck Bunny in 4K",
            "Wait, the 1080p one is better. Remove the other one",
        ],
        "cambia-de-idea-zh",
        &[
            "下载 4K 的 Big Buck Bunny",
            "等等，还是要 1080p 的，把另一个去掉",
        ],
    ),
    (
        "a-su-carpeta",
        "a-su-carpeta-en",
        &["Find the movie Amanecer Norte and download it to the folder Cine mudo"],
        "a-su-carpeta-zh",
        &["找到电影 Amanecer Norte，下载到 Cine mudo 文件夹"],
    ),
];

pub fn casos() -> Vec<Caso> {
    let de_siempre = |clave: &str| {
        casos::casos()
            .into_iter()
            .chain(nuevas::casos())
            .find(|c| c.clave == clave)
            .unwrap_or_else(|| panic!("no hay ninguno que se llame «{clave}»"))
    };
    TODOS
        .into_iter()
        .flat_map(|(clave, en, dice_en, zh, dice_zh)| {
            [(en, dice_en, EN), (zh, dice_zh, ZH)].map(|(suya, dice, contesta)| Caso {
                clave: suya,
                dice,
                contesta,
                ..de_siempre(clave)
            })
        })
        .collect()
}
