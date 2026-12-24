use api_helpers_rs::port;
use serde_json::{Value, json};

#[test]
fn extension_url_strips_one_leading_slash() {
    assert_eq!(
        port::extension_url(json!("abc"), json!("/popup.html")).unwrap(),
        json!("moz-extension://abc/popup.html")
    );
    assert_eq!(
        port::extension_url(json!("abc"), json!("//x")).unwrap(),
        json!("moz-extension://abc//x")
    );
}

#[test]
fn menu_key_reports_type_error_on_null() {
    assert_eq!(
        port::menu_key(Value::Null).unwrap_err(),
        "TypeError: Cannot read properties of null (reading 'id')"
    );
}
