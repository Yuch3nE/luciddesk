//! Build a typed, validated invocation. The executor owns IPC and continuation logic.
use crate::{Args, Format, help, shortcuts};
use luciddesk_api::Request;
use std::time::Duration;

pub(crate) struct Options {
    pub(crate) invocation: Invocation,
    pub(crate) format: Format,
    pub(crate) timeout: Duration,
}

pub(crate) enum Invocation {
    Query(Request),
    Preview(Request, Option<String>),
    Apply(Request),
    Shortcut(Shortcut),
}

pub(crate) struct Shortcut {
    pub(crate) operation: luciddesk_api::Operation,
    pub(crate) dry_run: bool,
    pub(crate) apply_id: String,
    pub(crate) protocol_version: u32,
    pub(crate) data_dir: Option<String>,
}

#[cfg(test)]
impl Options {
    pub(crate) fn direct(&self) -> &Request {
        match &self.invocation {
            Invocation::Query(r) | Invocation::Apply(r) | Invocation::Preview(r, _) => r,
            Invocation::Shortcut(_) => panic!("expected direct request"),
        }
    }

    pub(crate) fn operation(&self) -> Option<&luciddesk_api::Operation> {
        match &self.invocation {
            Invocation::Shortcut(s) => Some(&s.operation),
            _ => None,
        }
    }
}

pub(crate) fn build(args: &Args<'_>) -> Result<Options, String> {
    let command = args.command.as_str();
    let shortcut = shortcuts::supported(command);
    if args.help || (!shortcut && luciddesk_api::arguments(command).is_none()) {
        return Err(help::unknown_command(command));
    }
    let mut request = Request::new(command);
    let mut timeout = 10000;
    let mut input = None;
    let mut apply_id = None;
    let mut fields = std::collections::BTreeMap::new();
    let mut page_limit = None;
    let mut page_cursor = None;
    for &(arg, value) in &args.flags {
        match arg {
            "--dry-run" if shortcut => {}
            "--dry-run" => return Err("--dry-run requires a shortcut command".into()),
            "--unassigned" => request.unassigned = true,
            "--limit" => page_limit = Some(value.parse().map_err(|_| "invalid page limit")?),
            "--cursor" => page_cursor = Some(value.to_owned()),
            "--input" => input = Some(value),
            "--token" => request.token = Some(value.to_owned()),
            "--request-id" => value.clone_into(&mut request.request_id),
            "--apply-request-id" => apply_id = Some(value.to_owned()),
            "--id" => request.id = Some(value.to_owned()),
            "--pane" => request.pane = Some(value.to_owned()),
            "--data-dir" => {
                let path = std::fs::canonicalize(value)
                    .map_err(|e| format!("invalid data directory: {e}"))?;
                request.data_dir = Some(path.to_string_lossy().into_owned());
            }
            "--timeout-ms" => {
                timeout = value
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=60000).contains(n))
                    .ok_or("timeout must be 1..60000 ms")?;
            }
            "--protocol-version" => {
                request.protocol_version = value.parse().map_err(|_| "invalid protocol version")?;
            }
            _ => {
                let Some((field, kind)) = shortcuts::flag(arg).filter(|_| shortcut) else {
                    return Err(format!(
                        "{} does not accept {arg}",
                        command.replace('.', " ")
                    ));
                };
                fields.insert(field.into(), kind.parse(arg, value)?);
            }
        }
    }
    if let Some(id) = &apply_id {
        if request.command != "plan.preview" || *id == request.request_id {
            return Err("--apply-request-id requires plan preview and a distinct ID".into());
        }
        Request::validate_request_id(id)?;
    }
    if page_limit.is_some() || page_cursor.is_some() {
        let page = Some(luciddesk_api::PageRequest {
            limit: page_limit,
            cursor: page_cursor,
        });
        match luciddesk_api::arguments(&request.command) {
            Some(luciddesk_api::Arguments::Folder) => request.folder_page = page,
            Some(luciddesk_api::Arguments::Search) => request.search_page = page,
            _ => return Err("--limit and --cursor require folder get or search get".into()),
        }
    }
    let invocation = if shortcut {
        if request.token.is_some() || request.unassigned {
            return Err("shortcut commands reject --token and --unassigned".into());
        }
        Request::validate_request_id(&request.request_id)?;
        let operation = shortcuts::operation(
            command,
            request.id.take(),
            request.pane.take(),
            fields,
            input.map(read_input).transpose()?,
        )?;
        Invocation::Shortcut(Shortcut {
            operation,
            dry_run: args.dry_run(),
            apply_id: request.request_id,
            protocol_version: request.protocol_version,
            data_dir: request.data_dir,
        })
    } else {
        direct(request, input, apply_id)?
    };
    Ok(Options {
        invocation,
        format: args.format,
        timeout: Duration::from_millis(timeout),
    })
}

fn direct(
    mut request: Request,
    input: Option<&str>,
    apply_id: Option<String>,
) -> Result<Invocation, String> {
    use luciddesk_api::{Command, PlanCommand};
    if let Some(input) = input {
        if request.command != "plan.preview" {
            return Err("--input is only valid for plan preview or shortcut commands".into());
        }
        request.plan =
            Some(luciddesk_api::decode_json(&read_input(input)?).map_err(|e| e.to_string())?);
    }
    Ok(match Command::try_from(&request)? {
        Command::Plan(PlanCommand::Preview(_)) => Invocation::Preview(request, apply_id),
        Command::Plan(PlanCommand::Apply(_)) => Invocation::Apply(request),
        _ => Invocation::Query(request),
    })
}

fn read_input(path: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut reader: Box<dyn Read> = if path == "-" {
        Box::new(std::io::stdin())
    } else {
        Box::new(std::fs::File::open(path).map_err(|e| e.to_string())?)
    };
    let mut bytes = Vec::new();
    reader
        .by_ref()
        .take((luciddesk_api::MAX_FRAME + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > luciddesk_api::MAX_FRAME {
        return Err("input exceeds 4 MiB".into());
    }
    Ok(bytes)
}
