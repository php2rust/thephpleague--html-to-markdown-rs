//! What PHP's `FILTER_VALIDATE_EMAIL`, which `LinkConverter` asks, says of
//! the addresses of `oracle/recorders/html_to_markdown_email.php`
//! (`data/email.json`).
//!
//! Upstream: none

use serde_json::Value as Json;

#[path = "../src/email.rs"]
mod email;

#[test]
fn validates_as_php() {
    let data: Json = serde_json::from_str(include_str!("data/email.json")).unwrap();
    let mut wrong = Vec::new();
    for case in data["emails"].as_array().unwrap() {
        let (address, valid) = (case[0].as_str().unwrap(), case[1].as_bool().unwrap());
        if email::is_valid(address) != valid {
            wrong.push((address, valid));
        }
    }
    assert_eq!(wrong, [] as [(&str, bool); 0]);
}
