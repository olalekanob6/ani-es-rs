use anyhow::{anyhow, Result};
use std::path::PathBuf;

#[derive(Debug)]
struct DoctorReport {
    mpv: Option<PathBuf>,
    fzf: Option<PathBuf>,
}

impl DoctorReport {
    fn detect() -> Self {
        Self::from_paths(which::which("mpv").ok(), which::which("fzf").ok())
    }

    fn from_paths(mpv: Option<PathBuf>, fzf: Option<PathBuf>) -> Self {
        Self { mpv, fzf }
    }

    fn is_healthy(&self) -> bool {
        self.mpv.is_some()
    }

    fn render_for(&self, platform: Platform) -> String {
        let mut lines = vec!["Diagnóstico de dependencias locales:".to_string()];
        match &self.mpv {
            Some(path) => lines.push(format!("[OK] mpv encontrado: {}", path.display())),
            None => {
                lines.push("[FALTA] mpv (necesario para reproducir)".to_string());
                lines.push(format!("  {}", platform.mpv_install_hint()));
            }
        }
        match &self.fzf {
            Some(path) => lines.push(format!("[OK] fzf encontrado: {}", path.display())),
            None => {
                lines.push(
                    "[AVISO] fzf no está instalado; solo se necesita para los menús interactivos."
                        .to_string(),
                );
                lines.push("  Puedes usar --no-fzf para evitar esos menús.".to_string());
                lines.push(format!("  {}", platform.fzf_install_hint()));
            }
        }
        if self.is_healthy() {
            lines.push("Diagnóstico correcto: mpv está disponible.".to_string());
        } else {
            lines.push(
                "Diagnóstico incompleto: instala mpv y vuelve a ejecutar `ani-es-rs doctor`."
                    .to_string(),
            );
        }
        lines.join("\n") + "\n"
    }
}

#[derive(Clone, Copy)]
enum Platform {
    Windows,
    Linux,
    Macos,
    Other,
}

impl Platform {
    fn current() -> Self {
        match std::env::consts::OS {
            "windows" => Self::Windows,
            "linux" => Self::Linux,
            "macos" => Self::Macos,
            _ => Self::Other,
        }
    }

    fn mpv_install_hint(self) -> &'static str {
        match self {
            Self::Windows => "Windows: instala mpv.exe y agrega su carpeta al PATH (puedes buscar paquetes con `winget search mpv`).",
            Self::Linux => "Instala mpv con tu gestor de paquetes (Debian/Ubuntu: `sudo apt install mpv`; Fedora: `sudo dnf install mpv`; Arch: `sudo pacman -S mpv`).",
            Self::Macos => "macOS: instala mpv con `brew install mpv`.",
            Self::Other => "Instala mpv con el gestor de paquetes de tu sistema y asegúrate de que esté en PATH.",
        }
    }

    fn fzf_install_hint(self) -> &'static str {
        match self {
            Self::Windows => "Windows: instala fzf con `winget install -e --id junegunn.fzf`.",
            Self::Linux => "Instala fzf con tu gestor de paquetes (Debian/Ubuntu: `sudo apt install fzf`; Fedora: `sudo dnf install fzf`; Arch: `sudo pacman -S fzf`).",
            Self::Macos => "macOS: instala fzf con `brew install fzf`.",
            Self::Other => "Instala fzf con el gestor de paquetes de tu sistema.",
        }
    }
}

/// Comprueba herramientas locales sin cargar configuración ni acceder a la red.
pub fn run() -> Result<()> {
    let report = DoctorReport::detect();
    print!("{}", report.render_for(Platform::current()));
    if report.is_healthy() {
        Ok(())
    } else {
        Err(anyhow!("falta la dependencia requerida mpv"))
    }
}

#[cfg(test)]
mod tests {
    use super::{DoctorReport, Platform};
    use std::path::PathBuf;

    #[test]
    fn missing_mpv_is_required_but_missing_fzf_is_only_a_warning() {
        let report = DoctorReport::from_paths(None, None);

        assert!(!report.is_healthy());
        let output = report.render_for(Platform::Windows);
        assert!(output.contains("mpv.exe"));
        assert!(output.contains("winget"));
        assert!(output.contains("fzf"));
        assert!(output.contains("--no-fzf"));
    }

    #[test]
    fn missing_optional_fzf_does_not_fail_when_mpv_is_present() {
        let report = DoctorReport::from_paths(Some(PathBuf::from("mpv.exe")), None);

        assert!(report.is_healthy());
        assert!(report.render_for(Platform::Windows).contains("[AVISO] fzf"));
    }

    #[test]
    fn found_mpv_and_fzf_show_the_resolved_paths() {
        let report = DoctorReport::from_paths(
            Some(PathBuf::from("/tools/mpv")),
            Some(PathBuf::from("/tools/fzf")),
        );

        assert!(report.is_healthy());
        let output = report.render_for(Platform::Linux);
        assert!(output.contains("/tools/mpv"));
        assert!(output.contains("/tools/fzf"));
        assert!(!output.contains("sudo apt install"));
    }

    #[test]
    fn missing_dependencies_show_distro_package_hints() {
        let report = DoctorReport::from_paths(None, None);
        let output = report.render_for(Platform::Linux);

        assert!(output.contains("sudo apt install mpv"));
        assert!(output.contains("sudo dnf install mpv"));
        assert!(output.contains("sudo pacman -S mpv"));
        assert!(output.contains("sudo apt install fzf"));
    }
}
