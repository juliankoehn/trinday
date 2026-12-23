use spike_oauth::sign_in::Secret;
use spike_oauth::vault;

/// Uses the real keyring, so it only runs on request.
#[test]
#[ignore]
fn stores_and_returns_a_secret() {
    vault::put("test", &Secret::new("value-1")).unwrap();
    assert_eq!(vault::get("test").unwrap().unwrap().expose(), "value-1");
    vault::clear().unwrap();
    assert!(vault::get("test").unwrap().is_none());
}
