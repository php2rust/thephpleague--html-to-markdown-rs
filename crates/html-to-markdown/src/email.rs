//! `filter_var($email, FILTER_VALIDATE_EMAIL) !== false`, which
//! `LinkConverter::isValidEmail()` asks, written from PHP's documentation
//! (RFC 5321 addresses without comments, folding whitespace or
//! dotless domains) and checked on the recorded links
//! (`tests/data/html_to_markdown.json`, and twigphp--Twig-rs
//! markdown-extra's): a dot-atom or quoted local part of
//! at most 64 bytes, `@`, then a domain name of two or more labels or an
//! address literal (`[IPv4]`, `[IPv6:...]`), at most 320 bytes in all.
//!
//! Upstream: none

use std::net::{Ipv4Addr, Ipv6Addr};

/// Whether PHP's email filter accepts the address.
pub fn is_valid(email: &str) -> bool {
    if email.len() > 320 {
        return false;
    }
    let Some(at) = email.rfind('@') else {
        return false;
    };
    let (local, domain) = (&email[..at], &email[at + 1..]);
    local.len() <= 64 && (is_dot_atom(local) || is_quoted(local)) && is_domain(domain)
}

fn is_atext(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~-".contains(&b)
}

fn is_dot_atom(s: &str) -> bool {
    !s.is_empty()
        && s.split('.')
            .all(|atom| !atom.is_empty() && atom.bytes().all(is_atext))
}

fn is_quoted(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'"' || bytes[bytes.len() - 1] != b'"' {
        return false;
    }
    let inner = &bytes[1..bytes.len() - 1];
    let mut i = 0;
    while i < inner.len() {
        match inner[i] {
            b'\\' => {
                if !inner.get(i + 1).is_some_and(|b| (0x20..=0x7e).contains(b)) {
                    return false;
                }
                i += 2;
            }
            b'"' => return false,
            b if (0x20..=0x7e).contains(&b) => i += 1,
            _ => return false,
        }
    }
    true
}

fn is_domain(domain: &str) -> bool {
    if let Some(literal) = domain.strip_prefix('[').and_then(|d| d.strip_suffix(']')) {
        return literal.strip_prefix("IPv6:").map_or_else(
            || literal.parse::<Ipv4Addr>().is_ok(),
            |v6| v6.parse::<Ipv6Addr>().is_ok(),
        );
    }
    let labels: Vec<&str> = domain.split('.').collect();
    domain.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|label| {
            let bytes = label.as_bytes();
            (1..=63).contains(&bytes.len())
                && bytes
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
                && bytes[0] != b'-'
                && bytes[bytes.len() - 1] != b'-'
        })
}

#[cfg(test)]
mod tests {
    use super::is_valid;

    #[test]
    fn validates_as_php() {
        assert!(is_valid("a@b.co"));
        assert!(is_valid("a.b+c@d-e.example"));
        assert!(is_valid("\"a b\"@c.com"));
        assert!(is_valid("a@[127.0.0.1]"));
        assert!(!is_valid("a@b"));
        assert!(!is_valid("a..b@c.com"));
        assert!(!is_valid("a@-b.com"));
        assert!(!is_valid("@b.com"));
    }
}
