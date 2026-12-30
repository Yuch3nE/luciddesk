mod args;
mod diagnostics;
mod executor;
mod feedback;
mod help;
mod next_step;
mod online;
mod output;
mod preview_summary;
mod shortcuts;
mod skill;

use args::{Args, Format};
use luciddesk_api::{Request, Response, VERSION};
use online::{Invocation, Options, Shortcut};
use std::{
    ffi::OsString,
    io::{self, IsTerminal, Write},
    process::ExitCode,
    time::Duration,
};

#[cfg(test)]
fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
    online::build(&Args::parse(&args.into_iter().collect::<Vec<_>>())?)
}

fn call(
    client: &mut Option<luciddesk_api::transport::Client>,
    request: &Request,
    timeout: Duration,
) -> Response {
    use luciddesk_api::transport::DispatchStage;
    let started = std::time::Instant::now();
    let result = (|| {
        if client.is_none() {
            *client = Some(
                luciddesk_api::transport::Client::new()
                    .map_err(|e| (e, DispatchStage::Connecting))?,
            );
        }
        client.as_mut().unwrap().call_tracked(request, timeout)
    })();
    let response = result.unwrap_or_else(|(error, stage)| stage.failure(request, &error));
    diagnostics::trace(request, &response, started.elapsed());
    response
}

// Help, versions, schema and the bundled skill never need an IPC client.
fn offline(args: &Args<'_>) -> Option<Result<String, String>> {
    let envelope = |data| {
        let response = Response::success("offline", serde_json::Value::Null, data);
        serde_json::to_string(&response).expect("offline response serialization")
    };
    let json = args.format.json();
    Some(if args.help {
        help::render(&args.command, args.format)
    } else {
        match args.command.as_str() {
            "--version" => Ok(if json {
                envelope(serde_json::json!({
                    "cli_version":env!("CARGO_PKG_VERSION"),
                    "protocol_version":VERSION,
                    "skill_version":luciddesk_skill::bundled().skill_version,
                    "output_options":["--text","--json","--agent"]
                }))
            } else {
                format!("luciddesk-cli {} protocol {VERSION}",env!("CARGO_PKG_VERSION"))
            }),
            "schema" => args.only(&[]).map(|()| luciddesk_api::PROTOCOL_SCHEMA.into()),
            "skill.show" => args.only(&["--file"]).and_then(|()| {
                let file = args.get("--file")
                    .or((args.format == Format::Agent).then_some("SKILL.md"));
                let Some(path) = file else {
                    return Ok(if json { envelope(skill::bundle()) } else { skill::ENTRYPOINT.into() });
                };
                let (_, content) = skill::FILES.iter().find(|(name, _)| *name == path)
                    .ok_or_else(|| format!("Unknown bundled skill file '{path}'"))?;
                Ok(if json {
                    envelope(serde_json::json!({"name":"luciddesk-control","format":"markdown","path":path,"content":content}))
                } else {
                    (*content).into()
                })
            }),
            _ => return None,
        }
    })
}

fn execute(args: &Args<'_>) -> Result<Response, String> {
    if args.command == "skill.install" {
        return skill::install::dispatch(args);
    }
    let options = online::build(args)?;
    let mut client = None;
    let mut response = executor::run(&options, |request, timeout| {
        call(&mut client, request, timeout)
    });
    if options.format == Format::Agent
        && let Invocation::Query(request) = &options.invocation
    {
        output::compact(request, options.timeout, &mut response);
    }
    Ok(response)
}

fn run(raw: &[OsString], out: &mut impl Write, terminal: bool) -> io::Result<i32> {
    let parsed = Args::parse(raw);
    let format = parsed
        .as_ref()
        .map_or_else(|_| Format::on_error(raw), |args| args.format);
    let mut response = match &parsed {
        Ok(args) => match offline(args) {
            Some(Ok(text)) => {
                writeln!(out, "{text}")?;
                return Ok(0);
            }
            Some(Err(message)) => next_step::invalid_input(message),
            None => execute(args).unwrap_or_else(next_step::invalid_input),
        },
        Err(message) => next_step::invalid_input(message),
    };
    if let Some(data) = response.data.as_mut()
        && data
            .pointer("/next_step/action")
            .and_then(serde_json::Value::as_str)
            == Some("read_help")
    {
        data["next_step"]["args"] = help::error_args(raw);
    }
    if format.json() {
        serde_json::to_writer(&mut *out, &response)?;
        writeln!(out)?;
    } else if response.error.is_some() {
        let _ = write!(
            io::stderr().lock(),
            "{}",
            diagnostics::error_text(&response)
        );
    } else {
        let command = parsed.as_ref().map_or("", |args| args.command.as_str());
        if (terminal || format == Format::Text)
            && let Some(text) = output::text(command, &response)
        {
            writeln!(out, "{text}")?;
        } else {
            serde_json::to_writer_pretty(&mut *out, &response.data)?;
            writeln!(out)?;
        }
    }
    Ok(response.exit_code())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let terminal = io::stdout().is_terminal();
    let mut out = io::BufWriter::new(io::stdout().lock());
    match run(&args, &mut out, terminal).and_then(|code| out.flush().map(|()| code)) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr().lock(), "Cannot write CLI output: {e}");
            ExitCode::FAILURE
        }
    }
}
