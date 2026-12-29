/// Include the heading so the installed version can display its release date.
pub(crate) fn version_lines<'a>(markdown: &'a str, version: &str) -> impl Iterator<Item = &'a str> {
    let mut lines = markdown.lines();
    let heading = lines.find(|line| {
        line.strip_prefix("## ").and_then(|title| title.split_whitespace().next()) == Some(version)
    });
    heading.into_iter().chain(lines.take_while(|line| !line.starts_with("## ")))
}
