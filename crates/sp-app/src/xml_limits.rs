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

#[cfg(test)]
mod tests {
    use super::too_many_attributes;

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
