//! `HtmlConverter::loadHtml()`: which of the encodings that a document
//! declares libxml decodes it with. Port of `Encodings`.
//!
//! Upstream: league/html-to-markdown src/Encodings.php src/HtmlConverter.php

use std::borrow::Cow;
use std::str;
use std::sync::LazyLock;

use php2rs_compatibility_tools::dom_html::{Kind, LoadError, Loaded, load_html_with};
use php2rs_compatibility_tools::regex::{Pcre, PcreError};

use crate::text::{is_ascii_space, trim};

/// Every label of an encoding which browsers would decode a document with if
/// a `<meta>` tag in it had that label. They take others for UTF-8 or
/// windows-1252 there, such as UTF-16, or do not decode them at all.
const SUPPORTED: &[&str] = &[
    "unicode-1-1-utf-8",
    "unicode11utf8",
    "unicode20utf8",
    "utf-8",
    "utf8",
    "x-unicode20utf8",
    "866",
    "cp866",
    "csibm866",
    "ibm866",
    "csisolatin2",
    "iso-8859-2",
    "iso-ir-101",
    "iso8859-2",
    "iso88592",
    "iso_8859-2",
    "iso_8859-2:1987",
    "l2",
    "latin2",
    "csisolatin3",
    "iso-8859-3",
    "iso-ir-109",
    "iso8859-3",
    "iso88593",
    "iso_8859-3",
    "iso_8859-3:1988",
    "l3",
    "latin3",
    "csisolatin4",
    "iso-8859-4",
    "iso-ir-110",
    "iso8859-4",
    "iso88594",
    "iso_8859-4",
    "iso_8859-4:1988",
    "l4",
    "latin4",
    "csisolatincyrillic",
    "cyrillic",
    "iso-8859-5",
    "iso-ir-144",
    "iso8859-5",
    "iso88595",
    "iso_8859-5",
    "iso_8859-5:1988",
    "arabic",
    "asmo-708",
    "csiso88596e",
    "csiso88596i",
    "csisolatinarabic",
    "ecma-114",
    "iso-8859-6",
    "iso-8859-6-e",
    "iso-8859-6-i",
    "iso-ir-127",
    "iso8859-6",
    "iso88596",
    "iso_8859-6",
    "iso_8859-6:1987",
    "csisolatingreek",
    "ecma-118",
    "elot_928",
    "greek",
    "greek8",
    "iso-8859-7",
    "iso-ir-126",
    "iso8859-7",
    "iso88597",
    "iso_8859-7",
    "iso_8859-7:1987",
    "sun_eu_greek",
    "csiso88598e",
    "csisolatinhebrew",
    "hebrew",
    "iso-8859-8",
    "iso-8859-8-e",
    "iso-ir-138",
    "iso8859-8",
    "iso88598",
    "iso_8859-8",
    "iso_8859-8:1988",
    "visual",
    "csiso88598i",
    "iso-8859-8-i",
    "logical",
    "csisolatin6",
    "iso-8859-10",
    "iso-ir-157",
    "iso8859-10",
    "iso885910",
    "l6",
    "latin6",
    "iso-8859-13",
    "iso8859-13",
    "iso885913",
    "iso-8859-14",
    "iso8859-14",
    "iso885914",
    "csisolatin9",
    "iso-8859-15",
    "iso8859-15",
    "iso885915",
    "iso_8859-15",
    "l9",
    "iso-8859-16",
    "cskoi8r",
    "koi",
    "koi8",
    "koi8-r",
    "koi8_r",
    "koi8-ru",
    "koi8-u",
    "csmacintosh",
    "mac",
    "macintosh",
    "x-mac-roman",
    "dos-874",
    "iso-8859-11",
    "iso8859-11",
    "iso885911",
    "tis-620",
    "windows-874",
    "cp1250",
    "windows-1250",
    "x-cp1250",
    "cp1251",
    "windows-1251",
    "x-cp1251",
    "ansi_x3.4-1968",
    "ascii",
    "cp1252",
    "cp819",
    "csisolatin1",
    "ibm819",
    "iso-8859-1",
    "iso-ir-100",
    "iso8859-1",
    "iso88591",
    "iso_8859-1",
    "iso_8859-1:1987",
    "l1",
    "latin1",
    "us-ascii",
    "windows-1252",
    "x-cp1252",
    "cp1253",
    "windows-1253",
    "x-cp1253",
    "cp1254",
    "csisolatin5",
    "iso-8859-9",
    "iso-ir-148",
    "iso8859-9",
    "iso88599",
    "iso_8859-9",
    "iso_8859-9:1989",
    "l5",
    "latin5",
    "windows-1254",
    "x-cp1254",
    "cp1255",
    "windows-1255",
    "x-cp1255",
    "cp1256",
    "windows-1256",
    "x-cp1256",
    "cp1257",
    "windows-1257",
    "x-cp1257",
    "cp1258",
    "windows-1258",
    "x-cp1258",
    "x-mac-cyrillic",
    "x-mac-ukrainian",
    "chinese",
    "csgb2312",
    "csiso58gb231280",
    "gb2312",
    "gb_2312",
    "gb_2312-80",
    "gbk",
    "iso-ir-58",
    "x-gbk",
    "gb18030",
    "big5",
    "big5-hkscs",
    "cn-big5",
    "csbig5",
    "x-x-big5",
    "cseucpkdfmtjapanese",
    "euc-jp",
    "x-euc-jp",
    "csiso2022jp",
    "iso-2022-jp",
    "csshiftjis",
    "ms932",
    "ms_kanji",
    "shift-jis",
    "shift_jis",
    "sjis",
    "windows-31j",
    "x-sjis",
    "cseuckr",
    "csksc56011987",
    "euc-kr",
    "iso-ir-149",
    "korean",
    "ks_c_5601-1987",
    "ks_c_5601-1989",
    "ksc5601",
    "ksc_5601",
    "windows-949",
];

static VALID_ISO_2022_JP: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| {
    Pcre::new(
        br"/^[^\x0E\x0F\x1B\x80-\xFF]*+(?:\x1B(?:\$[@B](?:[!-~]{2})++|\([BJ][^\x0E\x0F\x1B\x80-\xFF]++))*+(?:\x1B\([BJ])?\z/",
    )
});

/// `loadHtml($document, $html)`.
pub fn load_html(html: &[u8]) -> Result<Loaded, LoadError> {
    let candidates = candidates(html);
    let last = candidates.len() - 1;
    for (i, candidate) in candidates.iter().enumerate() {
        let is_utf8 = str::from_utf8(candidate).is_ok();
        let loaded = parse_html(candidate, is_utf8 && !candidate.is_ascii())?;
        let encoding = loaded.encoding.as_deref();
        // Some that browsers do not support, such as UTF-7, can turn harmless
        // text into tags. Checking the declarations themselves could miss one,
        // as they can be written in many ways.
        if !is_decoded_as_in_browsers(encoding, candidate) || fails_to_decode(&loaded, candidate) {
            break;
        }
        let is_taken_for_utf8 = encoding == Some("UTF-8") && !is_utf8;
        if i == last || (!is_taken_for_utf8 && !has_invalid_utf8(&loaded)) {
            return Ok(loaded);
        }
    }
    // Older versions of libxml could end a comment at any control characters
    // which it would have decoded
    let html = replace_invalid_utf8(html).replace(
        |c| matches!(c, '\x01'..='\x08' | '\x0B' | '\x0E'..='\x1F'),
        "\u{FFFD}",
    );
    parse_html(html.as_bytes(), true)
}

/// The document as it is, or with what could be in another encoding taken for
/// Latin-1.
fn candidates(html: &[u8]) -> Vec<Cow<'_, [u8]>> {
    if str::from_utf8(html).is_ok() {
        return vec![Cow::Borrowed(html)];
    }
    // Any other encoding which is declared might be supported, but only
    // applies to what comes after that
    let offsets = declarations(html);
    let mut candidates = Vec::new();
    // Not everything which looks like a declaration is one, such as in a
    // comment
    if let (Some(&first), Some(&last)) = (offsets.first(), offsets.last()) {
        let from = |offset: usize| {
            let (before, after) = html.split_at(offset);
            let mut candidate = replace_invalid_utf8(before).into_bytes();
            candidate.extend_from_slice(after);
            Cow::Owned(candidate)
        };
        candidates.push(Cow::Borrowed(html));
        candidates.push(from(first));
        if last != first {
            candidates.push(from(last));
        }
    }
    candidates.push(Cow::Owned(replace_invalid_utf8(html).into_bytes()));
    candidates
}

/// The offsets of `/<meta\s[^<]*?charset/i`.
fn declarations(html: &[u8]) -> Vec<usize> {
    let mut offsets = Vec::new();
    let mut offset = 0;
    for (i, tag) in html.split(|&b| b == b'<').enumerate() {
        let is_declaration = i > 0
            && tag.len() > 4
            && tag[..4].eq_ignore_ascii_case(b"meta")
            && is_ascii_space(tag[4])
            && tag[5..]
                .windows(7)
                .any(|name| name.eq_ignore_ascii_case(b"charset"));
        if is_declaration {
            offsets.push(offset - 1);
        }
        offset += tag.len() + 1;
    }
    offsets
}

/// `parseHtml()`: valid UTF-8 could only be garbled or cut off by a
/// declaration of anything else. Some encodings only use ASCII though, such
/// as ISO-2022-JP.
fn parse_html(html: &[u8], ignores_declared_encoding: bool) -> Result<Loaded, LoadError> {
    // Without this, libxml decodes the input as Latin-1
    let mut input = b"<?xml encoding=\"UTF-8\">".to_vec();
    input.extend_from_slice(html);
    load_html_with(&input, ignores_declared_encoding)
}

/// `Encodings::isDecodedAsInBrowsers($label, $html)`: whether libxml decodes
/// the document as browsers do, going by the encoding which it used.
fn is_decoded_as_in_browsers(label: Option<&str>, html: &[u8]) -> bool {
    let label = trim(label.unwrap_or_default()).to_ascii_lowercase();
    if label.is_empty() {
        return true;
    }
    // Invalid escape sequences could be left out, or let bytes through as
    // ASCII, where browsers do not
    if matches!(label.as_str(), "csiso2022jp" | "iso-2022-jp")
        && !VALID_ISO_2022_JP
            .as_ref()
            .ok()
            .and_then(|valid| valid.is_match(html).ok())
            .unwrap_or(false)
    {
        return false;
    }
    SUPPORTED.contains(&label.as_str())
}

/// With some encodings, libxml leaves out everything it had yet to parse when
/// a byte is not valid, such as the start of an attribute's value or comment,
/// whose contents would then be taken for tags.
fn fails_to_decode(loaded: &Loaded, html: &[u8]) -> bool {
    // Anything else is the same in all of the encodings which browsers support
    loaded.is_undecodable
        && loaded
            .encoding
            .as_deref()
            .is_some_and(|encoding| !encoding.eq_ignore_ascii_case("UTF-8"))
        && html.iter().any(|&b| b == 0x1b || b >= 0x80)
}

/// libxml lets some invalid bytes through, such as before an encoding is
/// declared. One could take the end of a code span with it once the output is
/// decoded, or cut off the rest.
fn has_invalid_utf8(loaded: &Loaded) -> bool {
    loaded.document.nodes.iter().any(|node| match &node.kind {
        Kind::Element { attributes, .. } => attributes
            .iter()
            .any(|attribute| str::from_utf8(attribute.value()).is_err()),
        _ => false,
    })
}

/// Takes each byte which is not part of a valid character for Latin-1, as
/// libxml does for most of them.
fn replace_invalid_utf8(html: &[u8]) -> String {
    let mut out = String::with_capacity(html.len());
    for chunk in html.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(chunk.invalid().iter().copied().map(char::from));
    }
    out
}
