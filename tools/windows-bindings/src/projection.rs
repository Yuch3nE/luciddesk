use std::{collections::HashSet, fs, path::Path};

/// The project uses every namespace selected by the filter. Inline the package modules and
/// resolve their Cargo feature gates, preserving the generated target and architecture gates.
pub fn inline_package(package: &Path) -> String {
    let manifest = fs::read_to_string(package.join("Cargo.toml")).unwrap();
    let features: HashSet<_> = manifest
        .lines()
        .filter_map(|line| line.split_once(" = [").map(|(name, _)| name))
        .collect();
    let mut output = String::from("pub mod Windows {\n");
    inline_module(&package.join("src/Windows"), &features, &mut output);
    output.push_str("}\n");
    output
}

fn inline_module(directory: &Path, features: &HashSet<&str>, output: &mut String) {
    let source = fs::read_to_string(directory.join("mod.rs")).unwrap();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("#[cfg(") {
            let mut attribute = line.to_owned();
            while !attribute.trim_end().ends_with(")]") {
                attribute.push('\n');
                attribute.push_str(lines.next().expect("incomplete generated cfg attribute"));
            }
            match feature_condition(attribute.trim(), features) {
                Some(true) => continue,
                Some(false) => output.push_str("#[cfg(any())]"),
                None => output.push_str(&attribute),
            }
        } else if let Some(name) = trimmed
            .strip_prefix("pub mod ")
            .and_then(|line| line.strip_suffix(';'))
        {
            let component = name.strip_prefix("r#").unwrap_or(name);
            assert!(
                component
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            );
            output.push_str(&format!("pub mod {name} {{\n"));
            inline_module(&directory.join(component), features, output);
            output.push('}');
        } else {
            output.push_str(line);
        }
        output.push('\n');
    }
}

fn feature_condition(attribute: &str, features: &HashSet<&str>) -> Option<bool> {
    if !attribute.contains("feature = ") {
        return None;
    }
    let expression = attribute
        .strip_prefix("#[cfg(")
        .unwrap()
        .strip_suffix(")]")
        .unwrap()
        .trim();
    let negative = expression
        .strip_prefix("not(")
        .and_then(|x| x.strip_suffix(')'));
    let expression = negative.unwrap_or(expression).trim();
    let list = expression
        .strip_prefix("all(")
        .and_then(|x| x.strip_suffix(')'))
        .unwrap_or(expression);
    for dependency in list.trim_end().trim_end_matches(',').split(',') {
        let feature = dependency
            .trim()
            .strip_prefix("feature = \"")
            .and_then(|x| x.strip_suffix('"'))
            .unwrap_or_else(|| panic!("unexpected generated feature gate: {attribute}"));
        assert!(
            features.contains(feature),
            "unknown generated feature: {feature}"
        );
    }
    Some(negative.is_none())
}
