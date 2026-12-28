//! Pure helpers for Windows process image names.

use crate::apps::AppCatalog;
use crate::observation::ProbeHit;
use meetcc_core::Pid;

/// True when `image_name` (for example `Zoom.exe`) matches a catalog app.
#[must_use]
pub fn image_name_matches(catalog: &AppCatalog, image_name: &str) -> bool {
    catalog.find_match(image_name).is_some()
}

/// Build a probe hit from a process id and image path.
#[must_use]
pub fn hit_from_process(catalog: &AppCatalog, pid: Pid, image_path: &str) -> Option<ProbeHit> {
    let file_name = image_path.rsplit(['\\', '/']).next().unwrap_or(image_path);
    catalog.find_match(file_name).map(|app| ProbeHit {
        app_name: app.name.clone(),
        app_id: app.id.clone(),
        pid: Some(pid),
    })
}

#[cfg(test)]
mod tests {
    use super::{hit_from_process, image_name_matches};
    use crate::apps::AppCatalog;
    use meetcc_core::Pid;

    #[test]
    fn zoom_exe_matches_catalog() {
        let catalog = AppCatalog::with_defaults();
        assert!(
            image_name_matches(&catalog, "Zoom.exe"),
            "Zoom.exe is known"
        );
        let hit = hit_from_process(&catalog, Pid::new(7), r"C:\Program Files\Zoom\bin\Zoom.exe")
            .expect("path matches Zoom");
        assert_eq!(hit.app_name, "Zoom");
    }

    #[test]
    fn notepad_does_not_match() {
        let catalog = AppCatalog::with_defaults();
        assert!(!image_name_matches(&catalog, "notepad.exe"));
    }
}
