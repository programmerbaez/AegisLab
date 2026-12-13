use aegis_core::{Language, Preferences, Storage, Theme};
use serde::{Deserialize, Serialize};

// Lista cerrada: la aceptación del asistente no se transfiere entre equipos.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Portable {
    version: u8,
    theme: Theme,
    language: Language,
    storage: Storage,
    cpu_percent: u8,
    memory_mb: u32,
    auto_backup: bool,
}

pub fn export(prefs: Preferences) -> Result<String, String> {
    serde_json::to_string_pretty(&Portable {
        version: 1,
        theme: prefs.theme,
        language: prefs.language,
        storage: prefs.storage,
        cpu_percent: prefs.cpu_percent,
        memory_mb: prefs.memory_mb,
        auto_backup: prefs.auto_backup,
    })
    .map_err(|_| "No se pudo exportar la configuración".into())
}

pub fn import(json: &str, current: &Preferences) -> Result<Preferences, String> {
    if json.len() > 4096 {
        return Err("La configuración excede 4 KiB".into());
    }
    let data: Portable = serde_json::from_str(json).map_err(|_| "Configuración no válida")?;
    if data.version != 1 {
        return Err("Versión de configuración no compatible".into());
    }
    let prefs = Preferences {
        theme: data.theme,
        language: data.language,
        storage: data.storage,
        cpu_percent: data.cpu_percent,
        memory_mb: data.memory_mb,
        auto_backup: data.auto_backup,
        setup_complete: current.setup_complete,
    };
    prefs.validate().map_err(|e| e.to_string())?;
    Ok(prefs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_settings_do_not_transfer_consent() {
        let prefs = Preferences {
            language: Language::En,
            setup_complete: true,
            ..Default::default()
        };
        let json = export(prefs.clone()).unwrap();
        assert!(!json.contains("setupComplete"));
        assert_eq!(import(&json, &prefs).unwrap(), prefs);
        assert!(
            !import(&json, &Preferences::default())
                .unwrap()
                .setup_complete
        );
    }

    #[test]
    fn rejects_unknown_keys_versions_and_invalid_limits() {
        let prefs = Preferences::default();
        let mut data: serde_json::Value =
            serde_json::from_str(&export(prefs.clone()).unwrap()).unwrap();
        for (key, value) in [
            ("apiKey", 1),
            ("version", 2),
            ("memoryMb", 1),
            ("cpuPercent", 101),
        ] {
            let original = data.clone();
            data[key] = value.into();
            assert!(import(&data.to_string(), &prefs).is_err());
            data = original;
        }
        assert!(import(&" ".repeat(4097), &prefs).is_err());
    }
}
