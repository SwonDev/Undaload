# Banco de descargas

Compara Undaload con qBittorrent, Transmission, rTorrent, aria2 y curl bajando y compartiendo lo mismo por la misma red simulada, en este Mac. No usa Internet, ni los programas ni los datos de la persona: cada pasada estrena carpeta y perfil, y al acabar los borra. De cada una se comprueba la huella SHA-256; la que no cuadra o no acaba consta como fallo. `ver` no espera a que acabe, así que no la comprueba.

## Ni se ve ni sale

Todo es de terminal: ningún programa enseña ventana ni icono. Y todos escuchan solo en `127.0.0.1`, sin DHT ni búsqueda en la red local. `banco.py` lo mira en cada pasada, al abrir y al cerrar cada programa, y se para si alguno escucha fuera: el cortafuegos le preguntaría a la persona. `lejos.py` es la excepción: habla con su máquina virtual. Undaload no escucha en ella, pero qBittorrent sí, y macOS puede preguntar por él; sin `--qbittorrent`, no pregunta por nada.

## Todo de una vez

```sh
scripts/banco/todo.sh TALLER
```

Prepara, mide todos los casos tres veces contra todos y enseña el resumen. Son un par de horas; si se corta, la misma orden sigue por donde iba. Admite las opciones de `banco.py`, como `--casos web,sube-cien`.

## Prepararlo

```sh
scripts/banco/preparar.sh TALLER despues
```

Deja en `TALLER` la red (`red.rs`), un Python con libtorrent para las semillas, qBittorrent sin interfaz (`qbittorrent-nox`, compilado del código que publican, con su huella comprobada; necesita conda, cmake y ninja) y el cliente de Undaload. Transmission y aria2 son los de Homebrew: `brew install transmission-cli aria2`. `preparar.sh` compila rTorrent, que solo se mide compartiendo, y baja un Caddy para los casos `h2-`, que no toca los certificados del sistema.

Para comparar dos versiones de Undaload, `preparar.sh` con otro nombre en cada una y `--undaload antes=… --undaload despues=…`.

## Usarlo

```sh
cd scripts/banco
TALLER/env/bin/python -W ignore -I banco.py --taller TALLER/medidas --red TALLER/red \
  --undaload despues=TALLER/undaload-despues --qbittorrent TALLER/qbittorrent-nox \
  --turno /tmp/midiendo --minutos 28 --casos latencia,ver --pasadas 5
```

`--turno` crea ese archivo mientras mide, para que quien lo mire no compile a la vez, y lo quita al salir. Lo medido queda en `resultados.csv`: si se corta, se sigue por donde iba, sin repetir lo que ya tenga el mismo nombre. Con `+ventana128` en el nombre de un Undaload (`--undaload fija+ventana128=…`) le pide a cada persona siempre 128 trozos por delante, en vez de según lo que dé. Para medir un binario nuevo, otro nombre u otro `--resultados`. `--resumen` enseña la mediana, la desviación, el mínimo y el máximo.

## Casos

| Caso | Qué simula |
|---|---|
| `rapido` | Una persona sin límite: el techo de cada programa, con el cifrado que trae de fábrica |
| `rapido-en-claro`, `rapido-cifrado` | Lo mismo cuando la otra persona solo admite conexiones en claro, o solo cifradas |
| `rapido-y-lentos` | Una a 20 MB/s y dieciséis a 200 KB/s |
| `latencia` | 100 ms de ida y vuelta, 100 MB/s |
| `lejos` | 300 ms de ida y vuelta, 50 MB/s |
| `de-todo` | Una cerca y otra a 300 ms, a 20 MB/s cada una, y ocho a 200 KB/s |
| `latencia-y-atascos` | Tres a 100 ms con parones de 300 ms |
| `mil-archivos` | Mil archivos de 10 a 210 KB |
| `cortes` | La conexión se cae 2 s de cada 8 |
| `repartido` | Ocho personas con un tercio del torrent cada una y una lenta que lo tiene entero |
| `cincuenta` | Cincuenta torrents de 10 MB a la vez |
| `ver` | Verlo mientras baja a 5 MB/s: primer dato y salto a la mitad |
| `enorme` | 20 GB |
| `web`, `web-sin-limite` | Un archivo por HTTP, a 20 MB/s por conexión y sin límite |
| `web-uno-cuatro` | Un archivo, de un servidor que con más de cuatro peticiones a la vez contesta 503 |
| `web-uno-dos-y-luego` | Un archivo, de uno que admite dos y contesta 429 pidiendo un segundo; a los tres segundos admite dieciséis |
| `web-una-basta` | Una conexión ya llena la línea: se mira cuántas se abren para nada |
| `web-tramo-lento` | Una de cada pocas conexiones va a 512 KB/s |
| `web-cincuenta` | Cincuenta archivos de 10 MB del mismo servidor |
| `web-cincuenta-cuatro`, `web-cincuenta-diez` | Los mismos cincuenta, de un servidor que con más de cuatro (o diez) peticiones a la vez contesta 503 |
| `web-doscientos` | Doscientos de 300 KB a 80 ms: manda lo que cuesta cada petición |
| `h2-doscientos`, `h2-lejos`, `h2-mediano` | HTTPS con HTTP/2 a 80 y 100 ms, con un Caddy de verdad: doscientos pequeños, uno de 400 MB y uno de 31 |
| `espejos`, `espejo-que-se-apaga` | El mismo archivo en tres sitios de 30 MB/s; y con uno que se apaga al segundo y medio |
| `sube-uno`, `sube-uno-lejos` | Compartir con uno solo: sin límite, y a 100 ms por una línea de 100 MB/s |
| `sube-cien`, `sube-cien-lejos` | Compartir con cien por esa línea, cerca y a 100 ms |
| `sube-van-y-vienen` | Cien, y la mitad se va y vuelve cada segundo y medio |
| `sube-cien-con-tope` | Cien, con el límite de subida que pone la persona |
| `siembra` | Un solo origen con 10 MB/s y ocho que se lo pasan entre ellos: cuándo lo tiene el último |
| `arranque-mil` | Abrir el programa con mil torrents ya bajados |

Compartiendo, quienes bajan no tocan el disco: comparan cada bloque con el original y lo tiran. `justicia` es el índice de Jain (1, todos lo mismo; 1/100, uno se lo lleva todo), `peor` es lo que recibe el que menos frente a lo normal, `primero` y `primero95` son lo que se espera al primer bloque, y `veces`, cuántas copias ha tenido que dar el origen. A los demás se les quitan los límites de ranuras y conexiones y se les ponen búferes grandes: si se gana, que no sea porque van mal puestos.

## Otra línea de verdad: `lejos.py`

Lo que hace falta ver con paquetes que se pierden y colas que se llenan va contra una máquina virtual de Lima, por una red que solo tienen ella y este Mac. Necesita un Debian `genericcloud` arm64 con su `SHA512SUMS` al lado, llamado `SUMAS`.

```sh
TALLER/env/bin/python scripts/banco/lejos.py --taller TALLER --imagen debian-13-genericcloud-arm64.qcow2 \
  --undaload antes+cede=ANTES --undaload nuevo+cede+respira=AHORA --casos web,web-y-un-directo
```

`+cede` se aparta al compartir y `+respira`, al bajar (`linea.rs`): con el mismo cliente con y sin él se ve lo que cuesta. `eco` es lo que tarda en contestar otro programa mientras tanto, en milisegundos, `otro`, los MB/s que se lleva, y `cedio`, si la app ha dicho que se apartaba.

| Caso | Qué simula |
|---|---|
| `limpia`, `perdida`, `perdida-subiendo` | Torrents a 100 Mb/s y 80 ms, sin perder nada y perdiendo uno de cada doscientos paquetes |
| `molesta-bajando`, `molesta-bajando-de-muchos`, `molesta-subiendo` | Torrents en una casa con 20 Mb/s, de cinco personas y de treinta, y compartiendo |
| `web`, `web-lejos`, `web-rapida`, `web-perdida` | Una directa sola: en esa casa, a 80 ms, a 300 Mb/s y con pérdidas |
| `web-y-un-directo`, `web-y-otra-descarga`, `web-y-una-copia` | La misma con alguien más desde el segundo 6: ve algo a 1 MB/s, baja a tope o sube a tope |
| `web-con-limite`, `web-con-limite-a-mitad` | Con un límite de 1 MB/s que pone la persona, desde el principio y a los diez segundos |
| `video`, `video-y-un-directo` | Por el paso por el que bajan los vídeos |

## Qué no mide

- **Pérdida de paquetes**, salvo con `lejos.py`. Provocarla en macOS exige ser administrador y tocar la red del Mac. `latencia-y-atascos` para el envío a ratos, que es lo que una pérdida le hace a TCP, pero no hace que TCP baje el ritmo.
- **Transmission** no llama a nadie en `127.0.0.1`: son las semillas quienes lo llaman a él. Su primer dato sale unos 10 s más tarde que en Internet.
- **CPU de los demás.** El cifrado de cada programa es el que trae de fábrica: Undaload cifra si la otra persona puede, y qBittorrent empieza en claro. `rapido-en-claro` y `rapido-cifrado` los igualan; en el segundo, a qBittorrent se le pide que cifre siempre, porque de fábrica no llega a conectar.

## Que con una VPN no salga nada por otro lado

`fugas.sh` ata la sesión a `lo0`, le da rastreadores, DHT y personas de fuera, y apunta a qué dirección y por qué interfaz sale cada conexión del proceso (`fugas.c`, que se interpone a `connect`, `sendto` y compañía). Falla si alguna no va atada. Incluye un control: sin VPN tiene que ver salidas sin atar.
