use super::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};

fn sample() -> Value {
    let mut r = json!({"schema":1,"status":"active","version":"0.1.10","notes":"更新内容\n\"例\"","expires":1001,"assets":{}});
    for (target, channel) in TARGETS {
        let suffix = if target.starts_with("windows") {
            "-setup.exe"
        } else {
            ".dmg"
        };
        r["assets"][target] = json!({
            "file":format!("seere-0.1.10-{target}{suffix}"),"size":32,"sha256":"a".repeat(64),
            "package":{"file":format!("seere-0.1.10-{channel}-full.nupkg"),"size":100,"sha256":"f".repeat(64)}
        });
    }
    r
}

fn sign(mut r: Value) -> (Value, String) {
    let pk = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(pk.as_ref()).unwrap();
    r.sort_all_objects();
    let sig = key.sign(&serde_json::to_vec(&r).unwrap());
    r["signature"] = json!(hex::encode(sig.as_ref()));
    (r, hex::encode(key.public_key().as_ref()))
}
#[test]
fn version_order_and_no_downgrades() {
    let (r, key) = sign(sample());
    let bytes = serde_json::to_vec(&r).unwrap();
    assert!(matches!(
        parse(&bytes, Some(&key), 1000, "0.1.9").unwrap(),
        Check::Available(_)
    ));
    for local in ["0.1.10", "0.2.0", "1.1.0"] {
        assert_eq!(
            parse(&bytes, Some(&key), 1000, local).unwrap(),
            Check::Current
        );
    }
    for v in [
        "0.1.1-beta",
        "1.1",
        "v1.0.0",
        "01.02.03",
        "1.2.3.0",
        "1.+1.0",
    ] {
        assert!(version(v).is_err())
    }
    assert!(parse(&bytes, Some(&key), 1001, VERSION).is_err());
}
#[test]
fn invalid_signature_or_asset_is_refused() {
    let (mut r, key) = sign(sample());
    r["notes"] = json!("changed");
    assert!(parse(r.to_string().as_bytes(), Some(&key), 999, VERSION).is_err());
    for ptr in [
        "/assets/windows-x64/package/file",
        "/assets/windows-arm64/file",
        "/assets/macos-arm64/sha256",
        "/assets/windows-arm64/package/sha256",
    ] {
        let mut r = sample();
        *r.pointer_mut(ptr).unwrap() = json!("../bad");
        let (r, key) = sign(r);
        assert!(parse(r.to_string().as_bytes(), Some(&key), 999, VERSION).is_err());
    }
    let mut r = sample();
    r["assets"].as_object_mut().unwrap().remove("macos-arm64");
    let (r, key) = sign(r);
    assert!(parse(r.to_string().as_bytes(), Some(&key), 999, VERSION).is_err());
}
#[test]
fn empty_or_paused_channel_is_not_an_update() {
    for state in ["pending", "paused"] {
        assert_eq!(
            parse(
                json!({"schema":1,"status":state}).to_string().as_bytes(),
                None,
                0,
                VERSION
            )
            .unwrap(),
            Check::Pending
        );
    }
    assert!(parse(b"{}", None, 0, VERSION).is_err());
    assert!(parse(b"not json", None, 0, VERSION).is_err());
}
#[test]
#[ignore = "explicit online smoke check"]
fn live_feed() {
    let result = check().unwrap();
    println!("Feed response: {result:?}");
}
#[test]
#[ignore = "cross-check the feed generator with an ephemeral test key"]
fn generated_feed() {
    let bytes = std::fs::read(std::env::var_os("TEST_UPDATE_FEED").unwrap()).unwrap();
    let key = std::env::var("TEST_UPDATE_KEY").unwrap();
    assert!(matches!(
        parse(&bytes, Some(&key), now().unwrap(), "0.0.1").unwrap(),
        Check::Available(_)
    ));
}
