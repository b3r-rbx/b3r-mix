//! Keeps the settings in a file.

use b3rmix_engine::model::Settings;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// `None` when there is nothing to read, as on the first start. A file that can't
/// be read is set aside instead of being overwritten.
pub fn load(file: &Path) -> Option<Settings> {
    let text = fs::read_to_string(file).ok()?;
    match Settings::from_json(&text) {
        Ok(settings) => {
            if Settings::is_older(&text) {
                // In case someone goes back to the version they came from.
                let _ = fs::write(file.with_extension("before-1.0.json"), text);
            }
            Some(settings)
        }
        Err(e) => {
            crate::problems::note(format!("the settings couldn't be read: {e}"));
            let _ = fs::rename(file, file.with_extension("broken.json"));
            None
        }
    }
}

/// Writes to a second file first, so a crash halfway never loses the old settings.
pub fn save(file: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("new.json");
    let mut out = fs::File::create(&new)?;
    out.write_all(settings.to_json().as_bytes())?;
    out.sync_all()?;
    drop(out);
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use b3rmix_engine::model::Action;

    #[test]
    fn saves_loads_and_sets_files_aside() {
        let folder = std::env::temp_dir().join(format!("b3r-mix-test-{}", std::process::id()));
        let file = folder.join("settings.json");
        assert!(load(&file).is_none());

        let mut settings = Settings::default();
        settings.apply(Action::ToggleMute { channel: 3 });
        save(&file, &settings).unwrap();
        settings.apply(Action::ToggleMute { channel: 1 });
        save(&file, &settings).unwrap();
        assert_eq!(load(&file), Some(settings));
        let before = folder.join("settings.before-1.0.json");
        assert!(!before.exists());

        let old = r#"{ "presets": {}, "preset": "gaming" }"#;
        fs::write(&file, old).unwrap();
        assert!(load(&file).is_some());
        assert_eq!(fs::read_to_string(before).unwrap(), old);

        fs::write(&file, "half a fi").unwrap();
        assert!(load(&file).is_none());
        assert_eq!(fs::read_to_string(folder.join("settings.broken.json")).unwrap(), "half a fi");
        fs::remove_dir_all(folder).unwrap();
    }
}
