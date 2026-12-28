# ymd-separate

Programa que separa una canción en voz e instrumental en tu equipo, sin enviar nada a internet. Lo usa [ymd](https://github.com/Sakuori/ymd).

No está pensado para usarse a mano: recibe el audio sin comprimir y dice cómo va en JSON. [PROTOCOL.md](PROTOCOL.md) describe la entrada y la salida.

## Dos modelos

|                      | Pequeño                                                              | Grande                                                                        |
| -------------------- | -------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| Modelo               | [MDX-Net de KUIELab](https://github.com/kuielab/mdx-net-submission)  | [Mel-Band RoFormer de Kimberley Jensen](https://huggingface.co/KimberleyJSN/melbandroformer) |
| Tamaño               | 30 MB                                                                | 252 MB, con pesos de 8 bits                                                   |
| Licencia             | MIT                                                                  | MIT                                                                           |
| Motor                | [rten](https://github.com/robertknight/rten), escrito en Rust        | [BSRoformer.cpp](https://github.com/chenmozhijin/BSRoformer.cpp), en C++      |
| Dónde corre          | Procesador                                                           | Gráfica: Vulkan en Windows y Linux, Metal en los Mac con Apple Silicon        |
| Canción de 4 minutos | 45 s y 0,8 GB de memoria                                             | 3 min y medio y 1 GB                                                          |

Los tiempos son de un portátil con un Ryzen 7 8845HS y su gráfica integrada, una Radeon 780M.

## Cómo está hecho

- El programa es de Rust, sin `unsafe` propio y sin código de red. La CI separa en Linux con la red cortada.
- El motor del modelo grande va aparte, como `ymd-separate-gpu`: la línea de órdenes de BSRoformer.cpp sin cambios, compilada aquí desde un commit fijo (`engine/`). Si falla, el programa lo dice y sigue en pie.
- La memoria no depende de la duración: la canción pasa por trozos.

## Modelos

Van aparte, en la versión [`models-1`](https://github.com/Sakuori/ymd-separate/releases/tag/models-1). `models.lock.json` dice de dónde sale cada archivo y su SHA-256, y [`licenses/models.md`](licenses/models.md) sus licencias.

El grande se publica en el formato de PyTorch, que puede ejecutar código al abrirse. El flujo **Models** lo convierte en un equipo aislado y solo lee datos; ymd nunca toca ese archivo.

## Desarrollo

```sh
cargo test                                     # sin modelos ni gráfica
python scripts/models.py get                   # deja los modelos en ./models
engine/build.sh x86_64-pc-windows-msvc         # el motor; necesita CMake y el SDK de Vulkan
cargo test --release -- --include-ignored      # separa de verdad
```

## Licencia

[MIT](LICENSE). Cada paquete incluye las licencias de las bibliotecas que lleva dentro.
