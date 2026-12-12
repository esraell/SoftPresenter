/// Bounds attributes before XML parsing, where checking for duplicates can be quadratic.
/// Each attribute needs a literal '=' outside quotes. Comments and CDATA may overcount.
pub(crate) fn too_many_attributes(text: &str, limit: usize) -> bool {
    let mut in_tag = false;
    let mut quote = None;
    let mut count = 0;
    for byte in text.bytes() {
        match byte {
            // A literal '<' cannot appear in an attribute value. Start fresh even if
            // a stray quote in a comment or CDATA looked like the start of a value.
            b'<' => {
                in_tag = true;
                quote = None;
                count = 0;
            }
            _ if !in_tag => {}
            _ if quote == Some(byte) => quote = None,
            _ if quote.is_some() => {}
            b'"' | b'\'' => quote = Some(byte),
            b'>' => in_tag = false,
            b'=' => {
                count += 1;
                if count > limit {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Bounds namespace declarations (`xmlns`) before XML parsing. The reader copies every
/// namespace in scope into each element that declares one, and compares each copy with the
/// element's growing list: a chain of nested elements that each declare one prefix takes time
/// with the cube of its depth (minutes for a file of a few hundred kilobytes), whatever its
/// number of nodes, and its depth is only known once it is read. True when `text` has the word
/// more than `limit` times, wherever it stands: words and attribute values may overcount.
pub(crate) fn too_many_namespaces(text: &str, limit: usize) -> bool {
    text.matches("xmlns").nth(limit).is_some()
}

/// As [`too_many_namespaces`], for a text whose elements each declare one side by side (a
/// slide's shapes), where the whole text's count says little: true when more than `limit`
/// declarations are in scope at once anywhere, an element's own with those of every element it
/// is in. That is what the reader's time grows with: an element that declares one costs at most
/// the square of `limit`. Elements are followed as the reader follows them (a comment, a CDATA
/// section and a processing instruction are passed over whole, so a tag written in one neither
/// opens nor closes anything; `<` stands nowhere else but at a tag's start). It can only count
/// too many: `xmlns` in a tag's or an attribute's name counts. A text with a document type
/// counts as too many, since what it declares is not followed.
pub(crate) fn too_many_namespaces_in_scope(text: &str, limit: usize) -> bool {
    // The open elements that declare any: how deep each is, and how many it declares. Never
    // more of them than `limit`.
    let mut declaring: Vec<(usize, usize)> = Vec::new();
    let (mut depth, mut in_scope) = (0_usize, 0_usize);
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let past = |opening: &str, ending: &str| {
            rest[opening.len()..].find(ending).map(|at| &rest[opening.len() + at + ending.len()..])
        };
        let after = if rest.starts_with("<!--") {
            past("<!--", "-->")
        } else if rest.starts_with("<![CDATA[") {
            past("<![CDATA[", "]]>")
        } else if rest.starts_with("<?") {
            past("<?", "?>")
        } else if rest.starts_with("<!") {
            return true;
        } else if rest.starts_with("</") {
            if declaring.last().is_some_and(|(at, _)| *at == depth) {
                in_scope -= declaring.pop().map_or(0, |(_, declared)| declared);
            }
            depth = depth.saturating_sub(1);
            past("</", ">")
        } else {
            // A start tag: to its `>` outside quotes, counting `xmlns` outside quotes.
            let bytes = rest.as_bytes();
            let (mut quote, mut declared, mut end) = (None, 0_usize, None);
            for (at, byte) in bytes.iter().copied().enumerate().skip(1) {
                match byte {
                    _ if quote == Some(byte) => quote = None,
                    _ if quote.is_some() => {}
                    b'"' | b'\'' => quote = Some(byte),
                    b'>' => {
                        end = Some(at);
                        break;
                    }
                    b'x' if bytes[at..].starts_with(b"xmlns") => declared += 1,
                    _ => {}
                }
            }
            if in_scope + declared > limit {
                return true;
            }
            let Some(end) = end else { return false };
            if bytes[end - 1] != b'/' {
                depth += 1;
                if declared > 0 {
                    declaring.push((depth, declared));
                    in_scope += declared;
                }
            }
            Some(&rest[end + 1..])
        };
        // A tag, comment or section that never ends: the reader refuses the text.
        let Some(after) = after else { return false };
        rest = after;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{too_many_attributes, too_many_namespaces, too_many_namespaces_in_scope};

    #[test]
    fn namespace_declarations_are_counted_in_the_whole_text() {
        let declared = |n: usize| -> String { (0..n).map(|n| format!("<a xmlns:p{n}=\"u\"/>")).collect() };
        assert!(!too_many_namespaces(&format!("<r>{}</r>", declared(64)), 64));
        assert!(too_many_namespaces(&format!("<r>{}</r>", declared(65)), 64));
        assert!(!too_many_namespaces("<r/>", 0));
        assert!(too_many_namespaces("<r xmlns=\"u\"/>", 0));
    }

    #[test]
    fn namespace_declarations_in_scope_are_an_elements_own_and_those_around_it() {
        let over = |text: &str, limit| too_many_namespaces_in_scope(text, limit);
        // Side by side, each element's declaration is out of scope before the next.
        let beside: String = (0..500).map(|n| format!("<a xmlns:p{n}=\"u\"><b/></a><c xmlns:q{n}='u'/>")).collect();
        assert!(!over(&format!("<r xmlns=\"u\" xmlns:r=\"u\">{beside}</r>"), 3));
        assert!(over(&format!("<r xmlns=\"u\" xmlns:r=\"u\">{beside}</r>"), 2));
        // One inside another, they add up; closed, they are let go.
        let nested = |n: usize| -> String {
            let open: String = (0..n).map(|n| format!("<a xmlns:p{n}=\"u\">")).collect();
            format!("{open}{}<a xmlns:last=\"u\"/>", "</a>".repeat(n))
        };
        assert!(!over(&nested(64), 64));
        assert!(over(&nested(65), 64));
        assert!(over("<a xmlns:a=\"u\"><b xmlns:b=\"u\"><c xmlns:c=\"u\"/></b></a>", 2));
        assert!(!over("<a xmlns:a=\"u\"><b xmlns:b=\"u\"/><c xmlns:c=\"u\"/></a>", 2));
        // A declaration's value, and a `>` in a value, are not tags.
        assert!(!over("<a t=\"> xmlns xmlns\" xmlns:a='xmlns>'><b xmlns:b=\"u\"/></a>", 2));
        // A closing tag written in a comment, a CDATA section or an instruction closes nothing.
        for hidden in ["<!-- </a> -->", "<![CDATA[</a>]]>", "<?note </a>?>"] {
            let text = format!("<a xmlns:a=\"u\">{hidden}<b xmlns:b=\"u\">{hidden}<c xmlns:c=\"u\"/></b></a>");
            assert!(over(&text, 2), "{hidden}");
            assert!(!over(&text, 3), "{hidden}");
        }
        // Nor does a start tag written in one open anything.
        assert!(!over("<a><!-- <b xmlns:b='u'> --><c xmlns:c=\"u\"/></a>", 1));
        // A document type is not followed: refused. A text cut short is the reader's to refuse.
        assert!(over("<!DOCTYPE a [<!ENTITY e \"</a>\">]><a/>", 64));
        assert!(!over("<a xmlns:a=\"u\"><b", 64));
        assert!(!over("", 0));
    }

    #[test]
    fn counts_only_unquoted_equals_inside_each_tag() {
        assert!(!too_many_attributes(r#"<tag a="x=y"/>"#, 1));
        assert!(too_many_attributes(r#"<tag a="x=y"/>"#, 0));
        assert!(!too_many_attributes(r#"<tag a='1' b="2"/>"#, 2));
        assert!(too_many_attributes(r#"<tag a='1' b="2"/>"#, 1));
        assert!(too_many_attributes(r#"<tag a="x>y=z" b='2'/>"#, 1));
        assert!(!too_many_attributes(r#"<tag a="1">x=y ' " <child b="2"/></tag>"#, 1));
    }

    #[test]
    fn a_new_tag_resets_a_stray_quote() {
        assert!(too_many_attributes(r#"<root><![CDATA["]]><tag a='1'/></root>"#, 0));
    }
}
