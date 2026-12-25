#![windows_subsystem = "windows"]

use raiox::{disks, i18n::Lang, run, update};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let has = |name: &str| args.iter().any(|a| a == name);
    if has("--version") {
        std::process::exit(update::version_code(update::VERSION));
    }
    if has("--watch-update") {
        return update::watch(value("--watch-update").and_then(|p| p.parse().ok()).unwrap_or(0));
    }
    if !has("--after-update") {
        update::clean();
    }
    let l = Lang::of_windows();
    if !run(l, value("--scan"), update::started) {
        // After an update the old version is watching, and takes this one away.
        if !has("--after-update") {
            disks::tell(
                l.t("Raio-X do Disco", "Disk X-Ray"),
                l.t(
                    "A janela não abriu: este programa precisa de um driver de vídeo com OpenGL 2.0 ou mais novo.",
                    "The window did not open: this program needs a video driver with OpenGL 2.0 or newer.",
                ),
            );
        }
        std::process::exit(1);
    }
}
