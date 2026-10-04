use std::fs;
use vemi_storage::generate_fixture;

fn files(root: &std::path::Path, rel: &str, out: &mut Vec<(String, Vec<u8>)>) {
    for e in fs::read_dir(root.join(rel)).unwrap() {
        let e = e.unwrap();
        let name = e.file_name().into_string().unwrap();
        let path = format!("{rel}/{name}");
        if e.file_type().unwrap().is_dir() {
            files(root, &path, out);
        } else {
            out.push((path, fs::read(e.path()).unwrap()));
        }
    }
}
#[test]
fn fixture_is_deterministic_mixed_uuidv7_and_refuses_existing_vault() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let x = generate_fixture(&a.path().join("one"), 120, 42).unwrap();
    let y = generate_fixture(&b.path().join("two"), 120, 42).unwrap();
    assert_eq!(x, y);
    assert!(x.iter().all(|id| id.as_uuid().get_version_num() == 7));
    let mut xf = vec![];
    let mut yf = vec![];
    files(&a.path().join("one"), "materials", &mut xf);
    files(&b.path().join("two"), "materials", &mut yf);
    assert_eq!(xf.len(), yf.len());
    assert!(
        xf.iter()
            .zip(&yf)
            .all(|(left, right)| left.0 == right.0 && left.1 == right.1)
    );
    assert!(generate_fixture(&a.path().join("one"), 1, 43).is_err());
    let vault = vemi_storage::Vault::open(a.path().join("one")).unwrap();
    assert_eq!(vault.get(x[2]).unwrap().id, x[2]);
}
