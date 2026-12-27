# Protocolo 1

ymd ejecuta el programa una vez por canción, lee su salida línea a línea y lo cierra para cancelar. Con el modelo grande hay un segundo proceso, `ymd-separate-gpu`, que termina solo en cuanto falta el primero.

## Entrada

```
ymd-separate --protocol 1 --audio mezcla.pcm --model modelo --out carpeta [--backend auto|cpu]
ymd-separate --protocol 1 --probe
ymd-separate --version
```

| Argumento    | Qué es                                                                                    |
| ------------ | ----------------------------------------------------------------------------------------- |
| `--protocol` | Obligatorio. Con otro número, el programa se niega                                        |
| `--audio`    | Muestras estéreo de 16 bits a 44,1 kHz, little-endian y sin cabecera                      |
| `--model`    | Uno de los dos modelos de la versión `models-1`. El archivo dice cuál es                  |
| `--out`      | Carpeta que ya existe, para las pistas                                                    |
| `--backend`  | Solo para el modelo grande. Con `cpu` no usa la gráfica y tarda unas diez veces más       |
| `--probe`    | Dice si este equipo tiene una gráfica que sirva para el modelo grande, y termina          |

En Windows, las rutas de `--model` y `--out` no pueden pasar de unos 230 caracteres con el modelo grande.

El programa no tiene código de red y solo escribe en `--out`. Del modelo mira el tamaño, no la suma SHA-256: esa la comprueba quien lo descarga.

## Pistas

`voice.pcm` e `instrumental.pcm`, en el mismo formato y con la misma duración que el audio. El instrumental es la canción menos la voz. Si ya existe una de las dos, falla sin tocarla.

Con el modelo grande hay mientras tanto dos archivos más, `segment.wav` y `segment-voice.wav`, de unos 180 MB entre los dos como mucho. Si el programa falla o se cierra, lo que haya en la carpeta se queda: la borra quien la creó.

## Salida

Un objeto JSON por línea en `stdout`, en UTF-8 y con menos de 1 KB por línea.

```
{"type":"ready","protocol":1,"total":240}
{"type":"progress","done":42,"total":240}
{"type":"done"}
{"type":"error","kind":"gpu","detail":"…"}
{"type":"probe","protocol":1,"gpu":true}
```

- **Orden:** `ready`, después `progress`, y al final un solo `done` o `error`. Un `error` puede llegar sin `ready`. Con `--probe` solo hay una línea, `probe`.
- **Hay éxito solo con `done` y código de salida 0.** Todo lo demás es un fallo, también si el programa se cierra sin decir nada.
- **`total` y `done`:** segundos de audio. `done` nunca retrocede ni pasa de `total`.
- **`stderr`** no forma parte del protocolo.
- **El tiempo lo limita quien lo ejecuta.** Un controlador gráfico colgado puede no devolver nunca un error. ymd espera 2 minutos hasta `ready` y 5 sin un `progress` nuevo.

| `kind`     | Qué falló                                                  | Qué conviene hacer               |
| ---------- | ---------------------------------------------------------- | -------------------------------- |
| `model`    | El modelo falta, no está entero o no es uno de los dos     | Volver a descargarlo             |
| `audio`    | El audio falta, está vacío o se cortó                      | Volver a extraerlo               |
| `gpu`      | No hay una gráfica que sirva, o dejó de responder          | Usar el modelo pequeño           |
| `memory`   | No alcanzó la memoria de la gráfica o del equipo           | Usar el modelo pequeño           |
| `disk`     | No se pudo escribir en `--out`                             | Liberar espacio                  |
| `internal` | Otra cosa, como un argumento desconocido                   | Mostrar `detail`                 |

`detail` es texto en inglés para un informe de error. No repite los argumentos ni lleva rutas.

## Cambios

Lo que añada un campo o un tipo de línea conserva el número: quien lee ignora lo que no conoce. Lo que cambie o quite algo lo sube.
