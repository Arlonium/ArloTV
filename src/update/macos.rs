//! Sous macOS, une version est un dossier `ArloTV.app`, livré dans une image disque.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Fichier de la release destiné à ce système.
pub const ASSET: &str = "ArloTV.dmg";

/// Dossier `.app` d'un exe rangé dans `ArloTV.app/Contents/MacOS`.
fn bundle_of(exe: &Path) -> Result<PathBuf, String> {
    // Ouverte là où elle a été téléchargée, une app tourne depuis une copie en lecture seule.
    if exe.components().any(|c| c.as_os_str() == "AppTranslocation") {
        return Err("Place ArloTV dans le dossier Applications, puis ouvre-le de nouveau.".into());
    }
    let bundle = exe.ancestors().nth(3).filter(|b| b.extension().is_some_and(|e| e == "app"));
    bundle.map(Path::to_owned).ok_or_else(|| "ArloTV ne tourne pas depuis son app.".into())
}

fn bundle() -> Result<PathBuf, String> {
    bundle_of(&std::env::current_exe().map_err(|e| format!("App introuvable : {e}"))?)
}

fn run(tool: &str, args: &[&Path]) -> Result<(), String> {
    let done = Command::new(tool).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{tool} : {e}"))?;
    if done.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&done.stderr).trim().to_owned();
    Err(if error.is_empty() { format!("{tool} a échoué.") } else { error })
}

pub fn apply(data: &[u8]) -> Result<(), String> {
    let bundle = bundle()?;
    let work = crate::store::cache_dir().join(format!("mise-a-jour-{}", std::process::id()));
    let result = install_image(data, &work, &bundle);
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Copie l'app de l'image disque `data` à la place de `bundle`. `work` : dossier de travail à créer.
fn install_image(data: &[u8], work: &Path, bundle: &Path) -> Result<(), String> {
    let (image, volume) = (work.join("ArloTV.dmg"), work.join("volume"));
    std::fs::create_dir_all(&volume)
        .and_then(|_| std::fs::write(&image, data))
        .map_err(|e| format!("Impossible de préparer la mise à jour : {e}"))?;
    let attach = ["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"].map(Path::new);
    run("/usr/bin/hdiutil", &[&attach[..], &[&volume, &image]].concat())?;
    // L'app est copiée à côté de l'ancienne : l'échange n'est ensuite qu'un changement de nom.
    let new = bundle.with_extension("new");
    let _ = std::fs::remove_dir_all(&new);
    // Sans attributs étendus : ils rendraient la signature invalide.
    let copied = run("/usr/bin/ditto", &[Path::new("--norsrc"), Path::new("--noextattr"), &volume.join("ArloTV.app"), &new]);
    let _ = run("/usr/bin/hdiutil", &["detach", "-quiet", "-force"].map(Path::new).into_iter().chain([&*volume]).collect::<Vec<_>>());
    copied
        .and_then(|_| run("/usr/bin/codesign", &[Path::new("--verify"), Path::new("--strict"), &new]))
        .and_then(|_| swap(&new, bundle).map_err(|e| e.to_string()))
        .map_err(|e| {
            let _ = std::fs::remove_dir_all(&new);
            format!("Impossible d'installer la mise à jour : {e}")
        })
}

fn swap(new: &Path, bundle: &Path) -> std::io::Result<()> {
    let old = bundle.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(bundle, &old)?;
    std::fs::rename(new, bundle).inspect_err(|_| {
        let _ = std::fs::rename(&old, bundle);
    })
}

/// `open` rend la nouvelle version indépendante de celle qui se ferme.
pub fn restart() -> Result<(), String> {
    run("/usr/bin/open", &[Path::new("-n"), &bundle()?]).map_err(|e| format!("Relance ArloTV à la main : {e}"))
}

/// Efface la version précédente. macOS l'accepte même si elle n'a pas fini de se fermer.
pub fn clean() {
    if let Ok(bundle) = bundle() {
        let _ = std::fs::remove_dir_all(bundle.with_extension("old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dossier_de_l_app() {
        let found = bundle_of(Path::new("/Applications/ArloTV.app/Contents/MacOS/ArloTV"));
        assert_eq!(found.unwrap(), Path::new("/Applications/ArloTV.app"));
        assert!(bundle_of(Path::new("/Users/a/ArloTV/target/debug/ArloTV")).is_err());
        let moved = "/private/var/folders/x/T/AppTranslocation/1-2/d/ArloTV.app/Contents/MacOS/ArloTV";
        assert!(bundle_of(Path::new(moved)).unwrap_err().contains("Applications"));
    }

    /// App signée, dont `Resources/version` contient `text`.
    fn fake_app(parent: &Path, text: &str) -> PathBuf {
        let app = parent.join("ArloTV.app");
        let contents = app.join("Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::create_dir_all(contents.join("Resources")).unwrap();
        std::fs::copy("/usr/bin/true", contents.join("MacOS/ArloTV")).unwrap();
        std::fs::write(contents.join("Info.plist"), "<plist><dict><key>CFBundleExecutable</key><string>ArloTV</string></dict></plist>").unwrap();
        std::fs::write(contents.join("Resources/version"), text).unwrap();
        run("/usr/bin/codesign", &[Path::new("--force"), Path::new("--sign"), Path::new("-"), &app]).unwrap();
        app
    }

    fn version(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/Resources/version")).unwrap()
    }

    fn image_of(source: &Path, image: &Path) -> Vec<u8> {
        let create = ["makehybrid", "-quiet", "-ov", "-hfs", "-hfs-volume-name", "Essai", "-o"].map(Path::new);
        run("/usr/bin/hdiutil", &[&create[..], &[image, source]].concat()).unwrap();
        std::fs::read(image).unwrap()
    }

    #[test]
    fn installation_depuis_une_image_disque() {
        let dir = std::env::temp_dir().join(format!("arlotv-test-{}", std::process::id()));
        let (source, installed, work) = (dir.join("source"), dir.join("installee"), dir.join("travail"));
        let (new, bundle) = (fake_app(&source, "nouvelle"), fake_app(&installed, "ancienne"));

        install_image(&image_of(&source, &dir.join("bonne.dmg")), &work, &bundle).unwrap();
        assert_eq!(version(&bundle), "nouvelle");
        assert_eq!(version(&installed.join("ArloTV.old")), "ancienne");
        assert!(!installed.join("ArloTV.new").exists());

        // Une image illisible, ou une app incomplète, laisse l'app en place.
        assert!(install_image(b"abime", &work, &bundle).is_err());
        std::fs::write(new.join("Contents/Resources/version"), "abimee").unwrap();
        assert!(install_image(&image_of(&source, &dir.join("abimee.dmg")), &work, &bundle).is_err());
        assert_eq!(version(&bundle), "nouvelle");
        assert!(!installed.join("ArloTV.new").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
