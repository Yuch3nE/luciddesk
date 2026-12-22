mod diagnostics;
mod executor;
mod feedback;
mod preview_summary;
mod help;
mod next_step;
mod skill;
mod shortcuts;
use luciddesk_api::{Request, Response, VERSION};
use std::{ffi::OsString, time::Duration};
struct Options {
    invocation: Invocation,
    json: bool,
    timeout: Duration,
}

enum Invocation {
    Query(Request),
    Preview(Request, Option<String>),
    Apply(Request),
    Shortcut(Shortcut),
}

struct Shortcut {
    operation: luciddesk_api::Operation,
    dry_run: bool,
    apply_id: String,
    protocol_version: u32,
    data_dir: Option<String>,
}

#[cfg(test)]
impl Options {
    fn direct(&self) -> &Request {
        match &self.invocation {
            Invocation::Query(r) | Invocation::Apply(r) | Invocation::Preview(r, _) => r,
            Invocation::Shortcut(_) => panic!("expected direct request"),
        }
    }

    fn operation(&self) -> Option<&luciddesk_api::Operation> {
        match &self.invocation {
            Invocation::Shortcut(s) => Some(&s.operation),
            _ => None,
        }
    }
}
// Reject option-shaped values before they can consume safety/output flags.
// Use JSON input for literal strings beginning with -- or equal to -h.
fn is_option(value: &str) -> bool {
    value.starts_with("--") || value == "-h"
}
// Only switches and shared options live here. Shortcut arity comes from FLAGS.
fn common_takes_value(flag: &str) -> Option<bool> {
    match flag {
        "--json" | "--dry-run" | "--unassigned" | "--help" | "-h" => Some(false),
        "--limit" | "--cursor" | "--input" | "--token" | "--request-id" | "--apply-request-id"
        | "--data-dir" | "--timeout-ms" | "--protocol-version" | "--dest" | "--file"
        | "--id" | "--pane" => Some(true),
        _ => None,
    }
}

fn takes_value(flag: &str) -> Option<bool> {
    common_takes_value(flag).or_else(|| shortcuts::flag(flag).map(|(_, kind)| kind != shortcuts::Kind::Switch))
}

fn option_value<'a>(args: &mut impl Iterator<Item = &'a OsString>, flag: &str) -> Result<&'a str, String> {
    let value = args.next().ok_or_else(|| format!("{flag} requires a value"))?
        .to_str().ok_or("invalid Unicode option")?;
    if is_option(value) {
        return Err(format!("{flag} requires a value before {value}; use --input JSON for literal option-like strings"));
    }
    Ok(value)
}
#[cfg(test)]
fn parse(args: Vec<OsString>) -> Result<Options, String> {
    parse_online(&args)
}

fn parse_online(args: &[OsString]) -> Result<Options, String> {
    let mut request = Request::new("");
    let mut json = false;
    let mut timeout = 10000;
    let mut words = Vec::new();
    let mut input = None;
    let mut apply_id = None;
    let mut fields = std::collections::BTreeMap::new();
    let mut dry_run = false;
    let mut page_limit = None;
    let mut page_cursor = None;
    let mut args = args.iter();
    let mut seen = std::collections::HashSet::new();
    while let Some(raw) = args.next() {
        let arg = raw.to_str().ok_or("arguments must be valid Unicode")?;
        if !arg.starts_with('-') {
            words.push(arg);
            continue;
        }
        if !seen.insert(arg) {
            return Err(format!("duplicate option {arg}"));
        }
        let value = match common_takes_value(arg) {
            Some(true) => option_value(&mut args, arg)?,
            Some(false) => "",
            None => {
                let (field, kind) = shortcuts::flag(arg).ok_or_else(|| format!("unknown option {arg}"))?;
                let raw = if kind == shortcuts::Kind::Switch { "" } else { option_value(&mut args, arg)? };
                fields.insert(field.into(), kind.parse(arg, raw)?);
                continue;
            }
        };
        match arg {
            "--json" => json = true,
            "--dry-run" => dry_run = true,
            "--unassigned" => request.unassigned = true,
            "--limit" => page_limit = Some(value.parse().map_err(|_| "invalid page limit")?),
            "--cursor" => page_cursor = Some(value.to_owned()),
            "--input" => input = Some(value.to_owned()),
            "--token" => request.token = Some(value.to_owned()),
            "--request-id" => request.request_id = value.to_owned(),
            "--apply-request-id" => apply_id = Some(value.to_owned()),
            "--id" => request.id = Some(value.to_owned()),
            "--pane" => request.pane = Some(value.to_owned()),
            "--data-dir" => {
                let path = std::fs::canonicalize(value)
                    .map_err(|e| format!("invalid data directory: {e}"))?;
                request.data_dir = Some(path.to_string_lossy().into_owned());
            }
            "--timeout-ms" => {
                timeout = value.parse::<u64>().ok()
                    .filter(|n| (1..=60000).contains(n))
                    .ok_or("timeout must be 1..60000 ms")?;
            }
            "--protocol-version" => {
                request.protocol_version = value.parse().map_err(|_| "invalid protocol version")?;
            }
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    request.command = words.join(".");
    if let Some(id) = &apply_id {
        if request.command != "plan.preview" || *id == request.request_id {
            return Err("--apply-request-id requires plan preview and a distinct ID".into());
        }
        Request::validate_request_id(id)?;
    }
    if page_limit.is_some() || page_cursor.is_some() {
        let page = Some(luciddesk_api::PageRequest { limit: page_limit, cursor: page_cursor });
        match luciddesk_api::arguments(&request.command) {
            Some(luciddesk_api::Arguments::Folder) => request.folder_page = page,
            Some(luciddesk_api::Arguments::Search) => request.search_page = page,
            _ => return Err("--limit and --cursor require folder get or search get".into()),
        }
    }
    Ok(Options {
        invocation: parse_invocation(request, input, fields, dry_run, apply_id)?,
        json,
        timeout: Duration::from_millis(timeout),
    })
}

fn parse_invocation(
    mut request: Request,
    input: Option<String>,
    fields: std::collections::BTreeMap<String, serde_json::Value>,
    dry_run: bool,
    apply_id: Option<String>,
) -> Result<Invocation, String> {
    use luciddesk_api::{Command, PlanCommand};
    let invocation = if shortcuts::supported(&request.command) {
        if request.token.is_some() || request.unassigned {
            return Err("shortcut commands reject --token and --unassigned".into());
        }
        Request::validate_request_id(&request.request_id)?;
        let payload = input.map(|path| read_input(&path)).transpose()?;
        let operation = shortcuts::operation(
            &request.command,
            request.id.take(),
            request.pane.take(),
            fields,
            payload,
        )?;
        Invocation::Shortcut(Shortcut {
            operation,
            dry_run,
            apply_id: request.request_id,
            protocol_version: request.protocol_version,
            data_dir: request.data_dir,
        })
    } else {
        if dry_run || !fields.is_empty() {
            return Err("mutation options require a shortcut command".into());
        }
        if let Some(input) = input {
            if request.command != "plan.preview" {
                return Err("--input is only valid for plan preview or shortcut commands".into());
            }
            request.plan =
                Some(luciddesk_api::decode_json(&read_input(&input)?).map_err(|e| e.to_string())?);
        }
        match Command::try_from(&request)? {
            Command::Plan(PlanCommand::Preview(_)) => Invocation::Preview(request, apply_id),
            Command::Plan(PlanCommand::Apply(_)) => Invocation::Apply(request),
            _ => Invocation::Query(request),
        }
    };
    Ok(invocation)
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
fn call(client: &mut Option<luciddesk_api::transport::Client>, request: &Request, timeout: Duration) -> Response {
    use luciddesk_api::transport::DispatchStage;
    let started = std::time::Instant::now();
    let result = (|| {
        if client.is_none() { *client = Some(luciddesk_api::transport::Client::new().map_err(|e| (e, DispatchStage::Connecting))?); }
        client.as_mut().unwrap().call_tracked(request, timeout)
    })();
    let response = result.unwrap_or_else(|(error, stage)| stage.failure(request, &error));
    diagnostics::trace(request, &response, started.elapsed());
    response
}
// Preserve option/value adjacency even when a path is missing before --json.
struct OfflineArgs<'a> {
    words: Vec<Option<&'a str>>,
    json_count: usize,
}

fn offline_args(args: &[OsString]) -> OfflineArgs<'_> {
    let mut words = Vec::new();
    let mut json_count = 0;
    let mut expecting_value = false;
    for word in args.iter().map(|arg| arg.to_str()) {
        if word == Some("--json") {
            json_count += 1;
            if !expecting_value {
                continue;
            }
        }
        words.push(word);
        expecting_value = !expecting_value && word.and_then(takes_value) == Some(true);
    }
    OfflineArgs { words, json_count }
}

fn offline_output(args: &OfflineArgs<'_>) -> Option<Result<String, String>> {
    let json_count = args.json_count;
    if json_count > 1 {
        return None; // Let the regular parser report duplicate options.
    }
    let words = args.words.as_slice();
    if words == [Some("schema")] {
        return Some(Ok(luciddesk_api::PROTOCOL_SCHEMA.into()));
    }
    let envelope = |data| {
        let response = Response::success("offline", serde_json::Value::Null, data);
        serde_json::to_string(&response).expect("skill serialization")
    };
    match words {
        [Some("skill"), Some("show")] => Some(Ok(if json_count == 1 {
            envelope(skill::bundle())
        } else {
            skill::ENTRYPOINT.into()
        })),
        [Some("skill"), Some("show"), Some("--file"), path @ ..] => Some((|| {
            let [Some(path)] = path else { return Err("--file requires one bundled skill path".into()); };
            if is_option(path) { return Err("--file requires a path before the next option".into()); }
            let (_, content) = skill::FILES.iter().find(|(name, _)| name == path)
                .ok_or_else(|| format!("Unknown bundled skill file '{path}'"))?;
            Ok(if json_count == 1 {
                envelope(serde_json::json!({"name":"luciddesk-control","format":"markdown","path":path,"content":content}))
            } else {
                (*content).into()
            })
        })()),
        _ => None,
    }
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let first = args.iter().find(|arg| *arg != "--json").and_then(|arg| arg.to_str());
    let offline = matches!(first, Some("schema" | "skill")).then(|| offline_args(&args));
    let wants_json = || offline.as_ref().map_or_else(
        || args.iter().any(|arg| arg == "--json"),
        |parsed| parsed.json_count > 0,
    );
    let (mut response, json) = if let Some(output) =
        help::output(&args).or_else(|| offline.as_ref().and_then(offline_output))
    {
        match output {
            Ok(text) => {
                println!("{text}");
                return;
            }
            Err(message) => (next_step::invalid_input(message), wants_json()),
        }
    } else if args == [OsString::from("--version")] {
        println!(
            "luciddesk-cli {} protocol {VERSION}",
            env!("CARGO_PKG_VERSION")
        );
        return;
    } else if let Some(response) = offline.as_ref().and_then(skill::install::dispatch) {
        (response, wants_json())
    } else {
        match parse_online(&args) {
            Err(error) => (next_step::invalid_input(error), wants_json()),
            Ok(options) => {
                let mut client = None;
                let response = executor::run(&options, |request, timeout| call(&mut client, request, timeout));
                (response, options.json)
            }
        }
    };
    if let Some(data) = response.data.as_mut()
        && data.pointer("/next_step/action").and_then(serde_json::Value::as_str) == Some("read_help")
    {
        data["next_step"]["args"] = help::error_args(&args);
    }
    let code = response.exit_code();
    if json {
        println!(
            "{}",
            serde_json::to_string(&response).expect("response serialization")
        );
    } else if response.error.is_some() {
        eprint!("{}", diagnostics::error_text(&response));
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&response.data).expect("response serialization")
        );
    }
    std::process::exit(code);
}
#[cfg(test)]
mod tests {
    use super::*;
    fn args(s: &str) -> Vec<OsString> {
        s.split_whitespace().map(Into::into).collect()
    }
    fn offline(command: &str) -> Option<Result<String, String>> {
        offline_output(&offline_args(&args(command)))
    }
    #[test]
    fn offline_commands_accept_global_json_without_ignoring_other_options() {
        let schema = offline("schema --json").unwrap();
        assert_eq!(offline("--json schema").unwrap(), schema);
        let skill = offline("skill show --json").unwrap();
        for command in ["--json skill show", "skill --json show"] {
            assert_eq!(offline(command).unwrap(), skill);
        }
        let response: Response = serde_json::from_str(&skill.unwrap()).unwrap();
        assert!(response.ok);
        assert_eq!(
            response.data.unwrap()["content"],
            offline("skill show").unwrap().unwrap()
        );
        for command in [
            "schema --json --json",
            "skill --json show --json",
            "schema --id 1",
            "skill show --timeout-ms 5",
        ] {
            assert!(offline(command).is_none());
            assert!(parse(args(command)).is_err());
        }
    }

    #[test]
    fn offline_skill_reads_return_only_the_selected_bundled_file() {
        let bundle = skill::bundle();
        for (path, expected) in skill::FILES {
            let command = format!("skill show --file {path}");
            let text = offline(&command).unwrap().unwrap();
            assert_eq!(text, *expected);
            let json = offline(&format!("--json {command}")).unwrap().unwrap();
            let data = serde_json::from_str::<Response>(&json).unwrap().data.unwrap();
            assert_eq!(data["path"], *path);
            assert_eq!(data["content"], bundle["files"][path]);
            assert!(data.get("files").is_none());
        }
        for command in ["skill show --file --json", "skill show --file ../Cargo.toml"] {
            assert!(offline(command).unwrap().is_err());
        }
    }
    #[test]
    fn missing_values_cannot_consume_safety_or_output_options() {
        for command in [
            "pane create --title --dry-run --json",
            "pane create --title test --request-id --dry-run",
            "pane update --id --dry-run --title test",
            "search query --id 1 --query --json",
            "plan apply --token --request-id fixed",
            "pane fit --id 1 --icon-columns --dry-run",
        ] {
            assert!(parse(args(command)).is_err(), "{command}");
        }
    }
    #[test]
    fn value_guard_preserves_negative_numbers_stdin_and_json_literals() {
        // The lexical parser accepts a sign. Geometry validation separately
        // rejects negative positions relative to the selected work area.
        let x = option_value(&mut args("-10").iter(), "--x").unwrap().to_owned();
        assert_eq!(shortcuts::Kind::Number.parse("--x", &x).unwrap().as_f64(), Some(-10.0));
        assert!(parse(args("pane geometry --id 1 --monitor m --x -10 --y 0 --width 300 --height 200 --dry-run"))
            .err().unwrap().contains("geometry"));
        assert_eq!(option_value(&mut args("-").iter(), "--input").unwrap(), "-");
        let operation = shortcuts::operation("pane.create", None, None, Default::default(), Some(br#"{"title":"--dry-run"}"#.to_vec())).unwrap();
        assert!(matches!(operation, luciddesk_api::Operation::Create {title,..} if title == "--dry-run"));
    }
    #[test]
    fn options_validate_commands_and_filters() {
        assert!(parse(args("--json pane get --id 9007199254740993")).is_ok());
        assert!(parse(args("plan apply --token token --request-id retry-1 --json")).is_ok());
        assert!(parse(args("request get --id retry-1 --json")).is_ok());
        assert!(parse(args("settings get --json")).is_ok());
        assert!(parse(args("font list --json")).is_ok());
        assert!(parse(args("folder get --id 1 --json")).is_ok());
        assert!(parse(args("search get --id 1 --json")).is_ok());
        for limit in [0, 25, 500] {
            let options = parse(args(&format!("search get --id 1 --limit {limit}"))).unwrap();
            assert_eq!(options.direct().search_page.as_ref().unwrap().limit, Some(limit));
        }
        for s in [
            "pane get",
            "status --id 1",
            "item list --pane 1 --unassigned",
            "pane remove",
            "plan preview",
            "plan apply",
            "status --token token",
            "request get",
            "status --timeout-ms 0",
            "status --json --json",
        ] {
            assert!(parse(args(s)).is_err(), "{s}");
        }
    }

    #[test]
    fn noncanonical_pane_ids_are_rejected_for_reads_and_writes_only() {
        for id in ["01", "+1", "0", "9223372036854775808"] {
            for cmd in ["pane get --id", "item list --pane", "pane remove --id",
                        "tab merge --id 1 --into", "pane snap --id 1 --side top --target"] {
                assert!(parse(args(&format!("{cmd} {id}"))).is_err(), "{cmd} {id}");
            }
            assert!(parse(args(&format!("request get --id {id}"))).is_ok());
        }
        assert!(parse(args("pane get --id 9223372036854775807")).is_ok());
    }

    #[test]
    fn encoded_request_limit_is_checked_before_connecting_and_is_not_retryable() {
        let mut plan = serde_json::json!({
            "protocol_version":1,
            "base":{"instance_id":"a","state_version":"1","inventory_version":"1","topology_token":"1"},
            "operations":[{"op":"settings.update","values":{"desktop.classification":""}}]
        });
        let room = luciddesk_api::MAX_FRAME - serde_json::to_vec(&plan).unwrap().len();
        plan["operations"][0]["values"]["desktop.classification"] = "x".repeat(room).into();
        let bytes = serde_json::to_vec(&plan).unwrap();
        assert_eq!(bytes.len(), luciddesk_api::MAX_FRAME);
        let mut options = parse(args("status")).unwrap();
        let mut preview = Request::new("plan.preview");
        preview.plan = Some(luciddesk_api::decode_json(&bytes).unwrap());
        options.invocation = Invocation::Preview(preview, None);
        let mut client = Some(luciddesk_api::transport::Client::at("unused"));
        let result = executor::run(&options, |request, timeout| call(&mut client, request, timeout));
        assert_eq!(result.exit_code(), 2);
        let data = result.data.unwrap();
        assert_eq!(data["dispatch_started"], false);
        assert_eq!(data["next_step"]["action"], "read_help");
        assert!(data["next_step"].get("stdin_json").is_none());
    }

    #[test]
    fn geometry_shortcut_rejects_overflow_before_connecting() {
        let cases = [
            "pane geometry --id 1 --monitor monitor --x 1e40 --y 0 --width 320 --height 240",
            "item position --id 1 --item-id item --x 1 --y -1e40",
        ];
        for command in cases {
            let error = parse(args(command)).err().expect("overflow must fail locally");
            assert!(error.contains("outside the finite f32 range"), "{error}");
        }
        let input = br#"{"pane_id":"1","monitor_id":"monitor","x":0,"y":0,"width":1e40,"height":240}"#;
        let error = shortcuts::operation("pane.geometry", None, None, Default::default(), Some(input.to_vec()))
            .err()
            .expect("shortcut JSON must also reject overflow");
        assert!(error.contains("outside the finite f32 range"), "{error}");
    }

    #[test]
    fn folder_paging_flags_only_extend_the_requested_read() {
        let original = parse(args("folder get --id 1 --json")).unwrap();
        assert!(serde_json::to_value(original.direct()).unwrap().get("folder_page").is_none());
        let first = parse(args("folder get --limit 25 --id 1 --json")).unwrap();
        let first = first.direct().folder_page.as_ref().unwrap();
        assert_eq!(first.limit, Some(25));
        assert!(first.cursor.is_none());
        let next = parse(args("folder get --id 1 --cursor app:1:2:25:25 --json")).unwrap();
        assert_eq!(next.direct().folder_page.as_ref().unwrap().cursor.as_deref(), Some("app:1:2:25:25"));
        assert!(parse(args("organize preview --json")).unwrap().operation().is_none());
        for command in ["folder get --id 1 --limit 0", "folder get --id 1 --limit 501",
                        "folder get --id 1 --cursor --json", "search get --id 1 --limit 501",
                        "search get --id 1 --limit 0 --cursor next",
                        "organize preview --cursor token", "organize preview --dry-run"] {
            assert!(parse(args(command)).is_err(), "{command}");
        }
    }
}
