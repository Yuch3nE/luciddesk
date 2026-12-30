//! Lex argv once, before choosing offline tools, help or an IPC request.
//! No filesystem access, JSON input or connection is allowed at this stage.
use crate::{help, shortcuts};
use std::ffi::OsString;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Format {
    #[default]
    Auto,
    Text,
    Json,
    Agent,
}

impl Format {
    pub(crate) fn json(self) -> bool {
        matches!(self, Self::Json | Self::Agent)
    }

    // A malformed invocation must still report errors on the requested channel,
    // even when --json or --agent followed the option with a missing value.
    pub(crate) fn on_error(args: &[OsString]) -> Self {
        if args.iter().any(|s| s == "--agent") {
            Self::Agent
        } else if args.iter().any(|s| s == "--json") {
            Self::Json
        } else {
            Self::Auto
        }
    }
}

pub(crate) struct Args<'a> {
    pub(crate) command: String,
    pub(crate) help: bool,
    pub(crate) format: Format,
    pub(crate) flags: Vec<(&'a str, &'a str)>,
}

pub(crate) fn takes_value(flag: &str) -> Option<bool> {
    match flag {
        "--json" | "--agent" | "--text" | "--dry-run" | "--unassigned" | "--help" | "-h"
        | "--version" => Some(false),
        "--limit" | "--cursor" | "--input" | "--token" | "--request-id" | "--apply-request-id"
        | "--data-dir" | "--timeout-ms" | "--protocol-version" | "--dest" | "--file" => Some(true),
        _ => shortcuts::flag(flag).map(|(_, kind)| kind != shortcuts::Kind::Switch),
    }
}

fn option_value<'a>(
    args: &mut impl Iterator<Item = &'a OsString>,
    flag: &str,
) -> Result<&'a str, String> {
    let value = args
        .next()
        .ok_or_else(|| format!("{flag} requires a value"))?
        .to_str()
        .ok_or("invalid Unicode option")?;
    if value.starts_with("--") || value == "-h" {
        return Err(format!(
            "{flag} requires a value before {value}. Use --input JSON for literal option-like strings"
        ));
    }
    Ok(value)
}

impl<'a> Args<'a> {
    pub(crate) fn parse(raw: &'a [OsString]) -> Result<Self, String> {
        let mut args = raw.iter();
        let mut words = Vec::new();
        // The finite flag catalog bounds the list. Preserve input order for
        // diagnostics without allocating a map for a handful of switches.
        let mut flags = Vec::new();
        let mut format = Format::Auto;
        let mut help = false;
        let mut version = false;
        while let Some(raw) = args.next() {
            let arg = raw.to_str().ok_or("arguments must be valid Unicode")?;
            match arg {
                "--json" | "--agent" | "--text" => {
                    if format != Format::Auto {
                        return Err("Choose one output option: --text, --json or --agent".into());
                    }
                    format = match arg {
                        "--json" => Format::Json,
                        "--agent" => Format::Agent,
                        _ => Format::Text,
                    };
                }
                "help" if words.is_empty() && !help => help = true,
                "--help" | "-h" if !help => help = true,
                "--version" if !version => version = true,
                "--help" | "-h" | "--version" => return Err(format!("duplicate option {arg}")),
                flag if flag.starts_with('-') => {
                    let value = match takes_value(flag) {
                        Some(true) => option_value(&mut args, flag)?,
                        Some(false) => "",
                        None => return Err(format!("unknown option {flag}")),
                    };
                    if flags.iter().any(|&(name, _)| name == flag) {
                        return Err(format!("duplicate option {flag}"));
                    }
                    flags.push((flag, value));
                }
                word => words.push(word),
            }
        }

        if version {
            if help || !words.is_empty() || !flags.is_empty() {
                return Err("Use --version alone or with an output option".into());
            }
            words.push("--version");
        }
        if help && !flags.is_empty() {
            return Err("Help accepts only a command name and an output option".into());
        }

        // Positional IDs are unambiguous only for these read-only commands.
        if !help
            && let [
                resource @ ("pane" | "folder" | "search" | "request"),
                "get",
                id,
            ] = words.as_slice()
        {
            if flags.iter().any(|&(name, _)| name == "--id") {
                return Err(format!(
                    "Choose one ID form: {resource} get ID or {resource} get --id ID"
                ));
            }
            flags.push(("--id", id));
            words.pop();
        }
        let command = words.join(".");
        if !help && flags.is_empty() && (words.is_empty() || help::is_group(&command)) {
            help = true;
        }
        if !help && command == "skill.install" && words != ["skill", "install"] {
            return Err("Use skill install --dest PARENT".into());
        }
        if !help && format == Format::Agent && command == "plan.apply" {
            return Err("--agent only previews changes. After reviewing data.diff, use the exact review_then_apply args without --agent".into());
        }
        Ok(Self {
            command,
            help,
            format,
            flags,
        })
    }

    pub(crate) fn get(&self, flag: &str) -> Option<&'a str> {
        self.flags
            .iter()
            .find_map(|&(name, value)| (name == flag).then_some(value))
    }

    pub(crate) fn only(&self, allowed: &[&str]) -> Result<(), String> {
        if let Some((flag, _)) = self.flags.iter().find(|(flag, _)| !allowed.contains(flag)) {
            return Err(format!(
                "{} does not accept {flag}",
                self.command.replace('.', " ")
            ));
        }
        Ok(())
    }

    pub(crate) fn dry_run(&self) -> bool {
        self.format == Format::Agent || self.get("--dry-run").is_some()
    }
}

#[cfg(test)]
mod tests;
