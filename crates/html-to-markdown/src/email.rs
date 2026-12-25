//! `filter_var($email, FILTER_VALIDATE_EMAIL) !== false`, which
//! `LinkConverter::isValidEmail()` asks. What it accepts was learned from
//! PHP's answers (`oracle/recorders/html_to_markdown_email.php` has some):
//!
//! - the local part is atoms and quoted strings joined by dots; a quoted
//!   string has no space, tab or line break, unless a backslash is before it;
//! - it has at most 64 characters and the address at most 254, where a
//!   backslash and the character after it are one, and the quotes next to a
//!   character do not count (`is_too_long()`);
//! - the domain is two or more labels, of which the last starts with a
//!   letter, or an address literal, whose `::` stands for two or more groups.
//!
//! PHP also refuses some addresses with a long run of quoted strings, where
//! its regular expression gives up; this port accepts them.
//!
//! Upstream: none

use std::net::Ipv4Addr;

/// The bytes PHP's filter looks at.
const MAX_BYTES: usize = 320;
/// The characters of a local part, as [`is_too_long`] counts them.
const MAX_LOCAL: usize = 64;
/// The characters of an address, as [`is_too_long`] counts them.
const MAX_ADDRESS: usize = 254;

/// Whether PHP's email filter accepts the address.
pub fn is_valid(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return false;
    };
    email.len() <= MAX_BYTES && !is_too_long(email) && is_local(local) && is_domain(domain)
}

/// Whether the address, or its part before any `@`, has too many characters.
/// A quote belongs to the character before or after it. Where one has
/// neither, as in an empty quoted string at either end, the counting stops
/// and there is no limit.
fn is_too_long(email: &str) -> bool {
    let mut bytes = email.bytes().peekable();
    let mut count = 0;
    loop {
        let after_quote = bytes.next_if_eq(&b'"').is_some();
        match bytes.next() {
            Some(b'\\') if bytes.next().is_some_and(|b| b != 0x7f) => {}
            None | Some(b'"' | b'\\') => return false,
            // One before an `@` which ends the local part is not a part of it
            Some(b'@') if !after_quote && count > MAX_LOCAL => return true,
            Some(_) => {}
        }
        bytes.next_if_eq(&b'"');
        count += 1;
        if count > MAX_ADDRESS {
            return true;
        }
    }
}

/// Atoms and quoted strings joined by dots.
fn is_local(mut local: &str) -> bool {
    loop {
        let end = if local.starts_with('"') {
            quoted_len(local)
        } else {
            local.bytes().take_while(|&b| is_atext(b)).count()
        };
        if end == 0 {
            return false;
        }
        local = &local[end..];
        if local.is_empty() {
            return true;
        }
        let Some(rest) = local.strip_prefix('.') else {
            return false;
        };
        local = rest;
    }
}

fn is_atext(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~-".contains(&b)
}

/// The length of the quoted string at the start, or 0 if there is none.
fn quoted_len(s: &str) -> usize {
    let mut bytes = s.bytes().enumerate().skip(1);
    while let Some((i, b)) = bytes.next() {
        match b {
            b'"' => return i + 1,
            b'\\' if bytes.next().is_some_and(|(_, b)| b.is_ascii()) => {}
            b'\\' | b'\0' | b'\t' | b'\n' | b'\r' | b' ' => return 0,
            b if !b.is_ascii() => return 0,
            _ => {}
        }
    }
    0
}

fn is_domain(domain: &str) -> bool {
    if let Some(literal) = domain.strip_prefix('[').and_then(|d| d.strip_suffix(']')) {
        return match literal.split_at_checked(5) {
            Some((tag, address)) if tag.eq_ignore_ascii_case("IPv6:") => is_ipv6(address),
            _ => literal.parse::<Ipv4Addr>().is_ok(),
        };
    }
    domain.rsplit_once('.').is_some_and(|(first, last)| {
        is_label(last)
            && last.starts_with(|c: char| c.is_ascii_alphabetic())
            && first.split('.').all(is_label)
    })
}

fn is_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

/// An IPv6 address, which can end with an IPv4 address.
fn is_ipv6(address: &str) -> bool {
    let (groups, expected) = match address.rsplit_once(':') {
        Some((before, ipv4)) if ipv4.contains('.') => {
            if ipv4.parse::<Ipv4Addr>().is_err() {
                return false;
            }
            // The second colon of a `::` stays with the groups
            let groups = if before.ends_with(':') {
                &address[..=before.len()]
            } else {
                before
            };
            (groups, 6)
        }
        _ => (address, 8),
    };
    let count = |groups: &str| {
        if groups.is_empty() {
            return Some(0);
        }
        groups
            .split(':')
            .all(|g| (1..=4).contains(&g.len()) && g.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| groups.split(':').count())
    };
    match groups.split_once("::") {
        Some((before, after)) => count(before)
            .zip(count(after))
            .is_some_and(|(before, after)| before + after <= expected - 2),
        None => count(groups) == Some(expected),
    }
}
