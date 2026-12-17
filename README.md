# ani-es-rs — Anime en español desde tu terminal

[![Release](https://img.shields.io/github/v/release/olalekanob6/ani-es-rs)](https://github.com/olalekanob6/ani-es-rs/releases) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Busca, reproduce y continúa anime en español sin salir de la terminal. Una CLI en Rust que usa **mpv** para reproducir vídeo y **fzf** para elegir títulos y episodios.

Inspirada en [ani-es](https://github.com/Zhuchii/ani-es). Es una interfaz para los sitios compatibles, no aloja vídeo propio. Utiliza únicamente fuentes y contenido a los que tengas derecho de acceso.

## Instalación rápida

### Linux y macOS

Descarga y revisa el instalador antes de ejecutarlo:

```bash
curl -fsSLO https://raw.githubusercontent.com/olalekanob6/ani-es-rs/master/install.sh
less install.sh
bash install.sh --interactive
```

Hay binarios precompilados para Linux x86_64 y macOS Apple Silicon (arm64); para Windows x64, macOS Intel y otras arquitecturas, consulta la [guía de instalación](README_INSTALL.md), que incluye requisitos, verificación, compilación y desinstalación.

Necesitas `mpv` para reproducir vídeo; `fzf` es opcional para los menús interactivos. Ejecuta `ani-es-rs doctor` para comprobarlos.

## Qué puedes hacer

- Buscar títulos desde la terminal y navegar entre episodios.
- Reanudar desde el episodio y la posición guardados gracias al historial.
- Organizar tu lista de seguimiento (watchlist).
- Activar la reproducción automática del siguiente episodio.
- Usar menús interactivos con fzf o indicar el episodio desde la línea de comandos.
- En la rama de desarrollo: cambiar de proveedor y seleccionar pistas de audio y subtítulos cuando mpv las detecta.

## Uso

```bash
ani-es-rs
ani-es-rs naruto
ani-es-rs --continue
ani-es-rs history
ani-es-rs watchlist list
```

Para listar el historial sin fzf, usa `ani-es-rs history`; para borrarlo con confirmación, `ani-es-rs history --clear`. Consulta `ani-es-rs --help` para más opciones, como `--no-fzf`, `--episode` y `--auto-next`.

### Rama de desarrollo

Selecciona AnimeAV1 de forma explícita; JKAnime sigue siendo el proveedor predeterminado:

```bash
ani-es-rs --provider animeav1 bleach
ani-es-rs --provider animeav1 --no-fzf --episode 3 bleach
```

En el menú principal puedes cambiar de proveedor durante la sesión. Al reproducir capítulos de forma interactiva, si mpv detecta varias pistas de audio o alguna de subtítulos, espera a tu selección; si no detecta pistas o usas `--no-fzf`, conserva la selección predeterminada.

Usa el mismo proveedor al administrar o reanudar las entradas de historial y watchlist. Los registros antiguos sin proveedor se interpretan como JKAnime; `--continue` filtra por el proveedor activo. No se admiten entradas con el mismo título exacto en proveedores distintos: el CLI rechazará el conflicto. La reproducción depende del servidor y no todos los enlaces pueden abrirse directamente con mpv.

## Actualizaciones

`ani-es-rs update --check` consulta la última release sin modificar datos locales. `ani-es-rs update` pide confirmación; `--yes` acepta explícitamente la instalación. El binario se verifica con `SHA256SUMS` antes de reemplazarlo.

La actualización automática está disponible para Linux x86_64 y macOS arm64; en otras arquitecturas y Windows, descarga la versión correspondiente desde GitHub Releases. Si pacman administra el ejecutable, actualízalo mediante el gestor de paquetes. Los instaladores no instalan dependencias del sistema automáticamente.

## Contribuir

¿Has encontrado un error o tienes una sugerencia? Abre un [issue](https://github.com/olalekanob6/ani-es-rs/issues) o envía un pull request. Si te resulta útil, una estrella ayuda a que el proyecto llegue a más usuarios.

## Más información

- [Instalación, compatibilidad y desinstalación](README_INSTALL.md)
- [Historial de cambios](CHANGELOG.md)
- [Versiones publicadas](https://github.com/olalekanob6/ani-es-rs/releases)
- [Licencia MIT](LICENSE)
