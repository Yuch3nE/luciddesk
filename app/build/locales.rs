//! Compile the project's Fluent subset once. The executable only substitutes strings.
use flate2::{Compression, write::DeflateEncoder};
use fluent_syntax::ast::{Entry, Expression, InlineExpression, PatternElement};
use std::{collections::HashSet, fs, io, io::Write, path::Path};

fn compress(path: &Path, data: &str) -> io::Result<()> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data.as_bytes())?;
    fs::write(path, encoder.finish()?)
}

pub fn compile(out: &Path) -> io::Result<()> {
    let mut ids = String::new();
    for language in [
        "zh-CN", "zh-TW", "en-US", "ja-JP", "ko-KR", "de-DE", "ru-RU",
    ] {
        let source = fs::read_to_string(format!("locales/{language}.ftl"))?;
        let resource = fluent_syntax::parser::parse_runtime(source.as_str())
            .unwrap_or_else(|(_, errors)| panic!("{language}: {errors:?}"));
        let mut keys = String::new();
        let mut seen = HashSet::new();
        let mut messages = String::new();
        for entry in resource.body {
            let Entry::Message(message) = entry else {
                panic!("{language}: only Fluent messages are supported");
            };
            let id = message.id.name;
            assert!(seen.insert(id), "{language}/{id}: duplicate message");
            assert!(
                message.attributes.is_empty(),
                "{language}/{id}: unsupported attributes"
            );
            keys.push_str(id);
            keys.push('\0');
            let pattern = message
                .value
                .unwrap_or_else(|| panic!("{language}/{id}: missing value"));
            for element in pattern.elements {
                let text = match element {
                    PatternElement::TextElement { value } => value.into(),
                    PatternElement::Placeable {
                        expression: Expression::Inline(InlineExpression::StringLiteral { value }),
                    } => fluent_syntax::unicode::unescape_unicode_to_string(value),
                    PatternElement::Placeable {
                        expression: Expression::Inline(InlineExpression::VariableReference { id }),
                    } => {
                        messages.push('\x1f');
                        messages.push_str(id.name);
                        messages.push('\x1f');
                        continue;
                    }
                    PatternElement::Placeable { .. } => {
                        panic!("{language}/{id}: unsupported Fluent expression")
                    }
                };
                assert!(
                    !text.contains(['\0', '\x1f']),
                    "{language}/{id}: reserved separator"
                );
                messages.push_str(&text);
            }
            messages.push('\0');
        }
        // Each language uses the same message order. Store the ID index only once.
        assert!(!keys.is_empty(), "{language}: empty catalog");
        if ids.is_empty() {
            ids = keys;
            compress(&out.join("ids.deflate"), &ids)?;
        } else {
            assert!(
                keys == ids,
                "{language}: message IDs or order differ from zh-CN"
            );
        }
        compress(&out.join(format!("{language}.ftl.deflate")), &messages)?;
    }
    Ok(())
}
