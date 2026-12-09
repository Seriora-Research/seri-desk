#[cfg(any(debug_assertions, test))]
use specta_typescript::Typescript;
use tauri_specta::{collect_commands, Builder};

pub mod commands {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
    pub struct AppInfo {
        pub name: String,
        pub version: String,
        pub platform: String,
    }

    #[tauri::command]
    #[specta::specta]
    pub fn app_info() -> AppInfo {
        AppInfo {
            name: "Seri".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            platform: std::env::consts::OS.to_string(),
        }
    }
}

pub use commands::{app_info, AppInfo};

pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![commands::app_info])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();

    #[cfg(debug_assertions)]
    {
        let bindings_path =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/bindings/tauri.ts");
        builder
            .export(Typescript::default(), bindings_path)
            .expect("failed to export TypeScript bindings");
    }

    tauri::Builder::default()
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Seri");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn normalize_newlines(content: &str) -> String {
        content.replace("\r\n", "\n")
    }

    #[test]
    fn app_info_returns_package_metadata() {
        let info = app_info();
        assert_eq!(info.name, "Seri");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.platform, std::env::consts::OS);
    }

    #[test]
    fn typescript_bindings_are_up_to_date() {
        let bindings_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/bindings/tauri.ts");
        let temp_path =
            std::env::temp_dir().join(format!("seri-desk-bindings-{}.ts", std::process::id()));

        specta_builder()
            .export(Typescript::default(), &temp_path)
            .expect("failed to export TypeScript bindings");

        let generated = normalize_newlines(
            &std::fs::read_to_string(&temp_path).expect("failed to read generated bindings"),
        );
        let _ = std::fs::remove_file(&temp_path);

        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            if let Some(parent) = bindings_path.parent() {
                std::fs::create_dir_all(parent).expect("failed to create bindings directory");
            }
            std::fs::write(&bindings_path, &generated).expect("failed to write bindings");
            return;
        }

        let committed = normalize_newlines(&std::fs::read_to_string(&bindings_path).expect(
            "src/bindings/tauri.ts is missing; run UPDATE_BINDINGS=1 cargo test to generate it",
        ));

        assert_eq!(
            committed, generated,
            "src/bindings/tauri.ts is out of date; run UPDATE_BINDINGS=1 cargo test to regenerate"
        );
    }
}
