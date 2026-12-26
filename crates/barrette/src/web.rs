//! Talking to servers, through `curl`.
//!
//! Every system that Barrette runs on has it, and it knows better than anybody how to
//! do this. Anyone can see the arguments of a program, so what it is asked for goes
//! another way.

use std::{
    io::{self, Read as _, Write as _},
    process::{Command, Stdio},
};

/// What is the same for everything that is asked for.
const ALWAYS: &str = "silent\nshow-error\ngloboff\nconnect-timeout = 15\nmax-time = 60\n\
                      proto = \"=http,https\"\n";

/// Runs `curl` with the options that a configuration file can have. Returns what it
/// says, which may have `most` bytes, or for people why it did not work.
pub fn curl(options: &str, most: u64) -> Result<Vec<u8>, String> {
    let mut curl = Command::new("curl");
    curl.args(["--disable", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// Without a console window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        curl.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = curl.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => "The program curl is needed for this".into(),
        _ => error.to_string(),
    })?;
    if let Some(mut input) = child.stdin.take() {
        let options = format!("{ALWAYS}max-filesize = {most}\n{options}");
        let written = input.write_all(options.as_bytes());
        written.map_err(|error| error.to_string())?;
    }
    // Older versions only know that it is too much if the server says so before.
    let mut answer = Vec::new();
    let output = child.stdout.take();
    let read = output.map(|output| output.take(most + 1).read_to_end(&mut answer));
    if answer.len() as u64 > most {
        child.kill().ok();
        child.wait().ok();
        return Err("The answer is too long".into());
    }
    let done = child.wait_with_output();
    let done = done.map_err(|error| error.to_string())?;
    read.transpose().map_err(|error| error.to_string())?;
    if done.status.success() {
        return Ok(answer);
    }
    Err(reason(&String::from_utf8_lossy(&done.stderr)))
}

/// An option with a value that is taken as it is.
pub fn option(name: &str, value: &str) -> String {
    let value = value.replace('\\', "\\\\").replace('"', "\\\"");
    let value = value.replace('\n', "\\n").replace('\r', "\\r");
    format!("{name} = \"{value}\"\n")
}

/// The reason in what `curl` says: `curl: (6) Could not resolve host: example.org`.
fn reason(said: &str) -> String {
    let line = said.lines().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or("There was no answer").trim();
    let text = line.strip_prefix("curl: ").unwrap_or(line);
    let text = match text.split_once(") ") {
        Some((number, rest)) if number.starts_with('(') => rest,
        _ => text,
    };
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::TcpListener,
        time::{Duration, Instant},
    };

    #[test]
    fn nothing_in_a_value_is_an_option() {
        let value = option("url", r#"https://a.org/x"\"#);
        assert_eq!(value, "url = \"https://a.org/x\\\"\\\\\"\n");
        let value = option("data-raw", "a\"\noutput = \"/etc/x");
        assert_eq!(value.lines().count(), 1, "{value}");
    }

    /// A server that says something without end, and nothing about how long it is.
    fn endless() -> String {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let head = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
            stream.write_all(head.as_bytes()).unwrap();
            while stream.write_all(&[b'a'; 4096]).is_ok() {}
        });
        address
    }

    #[test]
    fn an_answer_without_end_is_not_read_to_the_end() {
        let start = Instant::now();
        assert!(curl(&option("url", &endless()), 100_000).is_err());
        // By itself, it would end after a minute.
        assert!(start.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn reasons_are_for_people() {
        let said = "curl: (6) Could not resolve host: example.org\n";
        assert_eq!(reason(said), "Could not resolve host: example.org");
        assert_eq!(reason("\n"), "There was no answer");
        assert_eq!(reason("something else"), "something else");
    }
}
