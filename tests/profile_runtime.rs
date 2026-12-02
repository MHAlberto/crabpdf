use crabpdf::{
    config::{Favorite, Preferences, ProfileSession, ProfileStore, StoredDocument},
    document::{PageColors, Zoom},
    layout::LayoutMode,
};
use std::{path::PathBuf, sync::Arc};

fn directory(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("artifacts/migration-tests")
        .join(format!(
            "{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
}
fn favorite(name: &str) -> Favorite {
    Favorite {
        path: name.into(),
        page: 0,
        label: name.into(),
    }
}

#[test]
fn asynchronous_sessions_flush_and_merge_using_each_windows_original_baseline() {
    let directory = directory("profile-session");
    let path = directory.join("preferences.toml");
    let (mut first, mut a, warning) = ProfileSession::open(Some(path.clone()), Arc::new(|| {}));
    assert!(warning.is_none());
    let (mut second, mut b, warning) = ProfileSession::open(Some(path.clone()), Arc::new(|| {}));
    assert!(warning.is_none());
    a.favorites.push(favorite("first.pdf"));
    first.request(a).unwrap();
    first.finish().unwrap();
    b.favorites.push(favorite("second.pdf"));
    second.request(b).unwrap();
    second.finish().unwrap();
    let merged = ProfileStore::load(&path).unwrap();
    assert_eq!(merged.favorites.len(), 2);
    assert!(
        merged
            .favorites
            .iter()
            .any(|f| f.path == std::path::Path::new("first.pdf"))
    );
    assert!(
        merged
            .favorites
            .iter()
            .any(|f| f.path == std::path::Path::new("second.pdf"))
    );
}

#[test]
fn asynchronous_storage_reports_failed_writes_without_replacing_an_unrelated_file() {
    let directory = directory("profile-failure");
    std::fs::create_dir_all(&directory).unwrap();
    let blocker = directory.join("blocked");
    std::fs::write(&blocker, b"keep this original file").unwrap();
    let path = blocker.join("preferences.toml");
    let (mut session, _, _) = ProfileSession::open(Some(path), Arc::new(|| {}));
    session.request(Preferences::default()).unwrap();
    assert!(session.finish().is_err());
    assert_eq!(std::fs::read(blocker).unwrap(), b"keep this original file");
}

#[test]
fn independent_window_saves_the_moved_view_without_erasing_other_origin_tabs() {
    let path = directory("profile-tab-move").join("preferences.toml");
    let view = |id: &str, file: &str| StoredDocument {
        view_id: Some(id.into()),
        path: file.into(),
        page: 4,
        zoom: Zoom::FitWidth,
        layout: LayoutMode::Single,
        continuous: true,
        rotation: 0,
        colors: PageColors::Original,
        manga: false,
        position: None,
    };
    let moved = view("before-move", "move.pdf");
    let stay = view("origin", "stay.pdf");
    let destination = view("destination", "move.pdf");
    let original = Preferences {
        session: vec![moved, stay.clone()],
        ..Preferences::default()
    };
    ProfileStore::save(&original, &path).unwrap();
    let (mut origin, mut source, warning) =
        ProfileSession::open(Some(path.clone()), Arc::new(|| {}));
    assert!(warning.is_none());
    let (mut child, mut target, warning) =
        ProfileSession::open_for_window(Some(path.clone()), Arc::new(|| {}), false);
    assert!(warning.is_none());
    target.session = vec![destination.clone()];
    child.request(target).unwrap();
    child.finish().unwrap();
    assert!(ProfileStore::load(&path).unwrap().session.contains(&stay));
    source.session = vec![stay.clone()];
    origin.request(source).unwrap();
    origin.finish().unwrap();
    assert_eq!(
        ProfileStore::load(&path).unwrap().session,
        [stay, destination]
    );
}
