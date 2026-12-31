## [Unreleased]

## [0.1.4] - 2026-12-31

### Added
- Proveedor seleccionable AnimeAV1 con `--provider animeav1`; JKAnime sigue como opción predeterminada.
- Helpers públicos de búsqueda, detalle y fuente de video parametrizados por `AnimeProvider`.
- Comando `ani-es-rs doctor` para comprobar `mpv` y `fzf` con diagnóstico por plataforma.
- Plantillas de issues (bug y mejora) y checklist de promoción para mantenedores.
- Scripts smoke de instalación publicada para Linux y Windows, integrados en el workflow de release.
- `cargo clippy` con Rust estable actual (tests de `update` al final del módulo).

### Changed
- Desde el menú principal se puede cambiar de proveedor durante la sesión; el reproductor ofrece selección de audio/subtítulos por capítulo cuando mpv expone esas pistas.
- El historial y la watchlist guardan el proveedor; los registros antiguos siguen leyéndose como JKAnime y `--continue` filtra por el proveedor activo.
- Las operaciones de reproducción y watchlist rechazan conflictos entre proveedores para evitar reutilizar o sobrescribir entradas por título.
- El selector de resultados conserva el slug para distinguir títulos duplicados.
- `--continue` respeta `--auto-next` y `--no-fzf`: empareja por título exacto y, si no hay coincidencia, usa el primer resultado.
- Linux/macOS installers download the latest published binary, verify `SHA256SUMS`, and install without requiring Rust; Windows uses the PowerShell installer and verifies the release asset.
- README installation instructions now surface the platform-specific install paths and supported prebuilt architectures.
- README orientado a usuarios en español, con inicio rápido y tabla de comandos.
- Added repository, README, keyword, and category metadata to the Cargo manifest to improve package discovery.
- PKGBUILD sincronizado con v0.1.4 con SHA-256 fijado y comprobación de metadatos en CI.

### Fixed
- Lectura IPC de mpv más robusta: respuestas parciales y timeouts acotados, incluido el named pipe de Windows.
- Migración del historial SQLite idempotente mediante marca `.sqlite-imported` para no restaurar historial ya borrado.
- Peticiones de fuente de JKAnime con timeout configurable y validación de mismo origen antes de seguir iframes.
- `install.sh` rechaza instalar si el destino es un directorio.
- En Windows, reemplazo del ejecutable compatible con PowerShell 5.1 y directorio de instalación añadido al PATH del usuario.

## [0.1.3] - 2026-11-11

### Added
- Comando `ani-es-rs update` con comprobación, consentimiento explícito y validación SHA-256 de assets de GitHub Releases.
- Workflow de publicación que compila assets para Linux, macOS y Windows y adjunta `SHA256SUMS`.
- El actualizador evita reemplazar binarios administrados por pacman; Windows indica actualización manual.
- El historial interactivo permite continuar un anime desde el episodio y la posición guardados, o borrarlo con confirmación.
- El historial muestra el episodio y la posición guardados de cada anime.
- Subcomando `history` para listar el historial sin fzf y vaciarlo con confirmación (`--clear`).
- `watchlist list` muestra el último episodio visto y ordena por fecha de alta.
- Helpers puros de watchlist con pruebas unitarias y `sorted_by_recent` en el historial.
- Pruebas unitarias de parseo del CLI.
- Marcas de tiempo en el archivo de log.

### Changed
- `select_episode` pide el número manualmente cuando la serie supera 5000 episodios.

### Fixed
- Se eliminó la doble lectura de argumentos en `main`.

## [0.1.2] - 2026-10-27

### Added
- Watchlist con subcomandos CLI: `ani-es-rs watchlist add/remove/list/mark-watching/mark-completed/mark-planned`.
- Menú interactivo de watchlist en el modo fzf.
- Auto-next episode ya estaba presente; ahora también se puede invocar desde watchlist.
- Tests unitarios para parsing de scraper (`search`, `detail`, `jkplayer`, `jkphp`, `mediafire`).
- Nota de compatibilidad Windows en README.

### Changed
- IPC de mpv usa puerto dinámico en lugar de `12345` hardcodeado.
- Limpieza de artefactos de debug (`examples/`).
- Mejora de mensajes en `--continue` cuando falta slug en el historial.

### Fixed
- Redirección de salida de mpv y flags de silencio para reducir ruido en terminal.

## [0.1.1] - 2026-10-27

### Added
- Tests unitarios para parsing de scraper (`search`, `detail`, `jkplayer`, `jkphp`, `mediafire`).
- Nota de compatibilidad Windows en README.

### Changed
- IPC de mpv usa puerto dinámico en lugar de `12345` hardcodeado.
- Limpieza de artefactos de debug (`examples/`).
- Mejora de mensajes en `--continue` cuando falta slug en el historial.

### Fixed
- Redirección de salida de mpv y flags de silencio para reducir ruido en terminal.

## [0.1.0] - 2026-10-26

### Added
- Port inicial de ani-es a Rust con soporte para jkanime.net.
- Menu interactivo con fzf: busqueda, continuar ultimo, historial.
- Modo non-interactive: `--no-fzf`, `--episode`, `--auto-next`.
- Logging a archivo en `~/.local/share/ani-es-rs/logs/ani-es-rs.log`.
- Configuracion por archivo en `~/.config/ani-es-rs/config.toml`.
- Colores ANSI y manejo de TTY para evitar colgar mpv en entornos no interactivos.
- Cache con TTL para respuestas del scraper en `~/.local/share/ani-es-rs/cache/scraper.json`.
- Historial con timestamps en `~/ani-es/history.json`.
- Instalador `install.sh` para binario release.
- PKGBUILD para Arch/CachyOS.
- CI basica en GitHub Actions.

### Changed
- Scraper movido a sistema de providers con trait `AnimeProvider`.
- Implementacion inicial para jkanime.net (`JkanimeProvider`).

### Fixed
- Corregida deteccion de TTY en player para entornos sin terminal interactiva.
- Corregido paso de cache a funciones de scraper.
- Corregido ejemplo `integration.rs` para compilar como binario.
