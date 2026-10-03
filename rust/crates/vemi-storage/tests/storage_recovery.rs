use std::fs;
use vemi_core::model::Metadata;
use vemi_storage::Vault;

fn meta() -> Metadata {
    Metadata {
        title: "Recovery fixture".into(),
        ..Default::default()
    }
}

#[test]
fn missing_entire_material_directory_preserves_last_snapshot() {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let m = v.capture_text(meta(), "last known body".into()).unwrap();
    fs::remove_dir_all(d.path().join(format!("materials/{}", m.id))).unwrap();
    assert!(
        v.reindex().is_err(),
        "missing source must not imply deletion"
    );
    let conn = rusqlite::Connection::open(d.path().join("index.sqlite3")).unwrap();
    let snapshot: String = conn
        .query_row(
            "SELECT snapshot FROM materials WHERE id=?1",
            [m.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<vemi_core::model::Material>(&snapshot).unwrap(),
        m
    );
}
