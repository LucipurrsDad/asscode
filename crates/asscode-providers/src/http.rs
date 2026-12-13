//! Minimal HTTP/1.1 client for Ollama's local API (plain HTTP, loopback by default). Handles chunked and
//! length-delimited bodies; Ollama streams newline-delimited JSON.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

fn connect(url: &str) -> Result<(TcpStream, String)> {
    let rest = url.strip_prefix("http://").context("only http:// addresses are supported")?;
    let host = rest.split('/').next().unwrap_or(rest);
    ensure!(!host.is_empty(), "the Ollama address has no host");
    let target = if host.contains(':') { host.to_owned() } else { format!("{host}:80") };
    let address = target.to_socket_addrs()?.next().context("cannot resolve the Ollama address")?;
    let stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(600)))?;
    Ok((stream, host.to_owned()))
}

fn request(url: &str, method: &str, path: &str, body: Option<&Value>) -> Result<BufReader<TcpStream>> {
    let body = body.map(serde_json::to_vec).transpose()?.unwrap_or_default();
    request_bytes(url, method, path, &body)
}

/// A request with a body given as JSON text (kept exactly as written, key order included).
fn request_bytes(url: &str, method: &str, path: &str, body: &[u8]) -> Result<BufReader<TcpStream>> {
    let (mut stream, host) = connect(url)?;
    let mut head =
        format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nConnection: close\r\n");
    if !body.is_empty() {
        head.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    Ok(BufReader::new(stream))
}

/// Reads the status line and headers; returns whether the body is chunked and its length if given.
fn response_head(reader: &mut impl BufRead) -> Result<(bool, Option<usize>)> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let status: u16 = line.split_whitespace().nth(1).and_then(|code| code.parse().ok()).context("bad HTTP response")?;
    let (mut chunked, mut length) = (false, None);
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        let header = line.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let value = value.trim();
            match name.trim().to_ascii_lowercase().as_str() {
                "transfer-encoding" => chunked = value.eq_ignore_ascii_case("chunked"),
                "content-length" => length = value.parse().ok(),
                _ => {}
            }
        }
    }
    if !(200..300).contains(&status) {
        let mut text = String::new();
        let _ = reader.take(4096).read_to_string(&mut text);
        bail!("Ollama answered HTTP {status}: {}", text.trim());
    }
    Ok((chunked, length))
}

/// Calls `line` with every complete line of the body.
fn body_lines(
    reader: &mut impl BufRead,
    chunked: bool,
    length: Option<usize>,
    line: &mut dyn FnMut(&str) -> Result<bool>,
) -> Result<()> {
    fn feed(bytes: &[u8], pending: &mut Vec<u8>, line: &mut dyn FnMut(&str) -> Result<bool>) -> Result<bool> {
        pending.extend_from_slice(bytes);
        while let Some(end) = pending.iter().position(|&byte| byte == b'\n') {
            let text: Vec<u8> = pending.drain(..=end).collect();
            if !line(String::from_utf8_lossy(&text).trim())? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    let mut pending = Vec::new();
    if chunked {
        loop {
            let mut size = String::new();
            reader.read_line(&mut size)?;
            let size =
                usize::from_str_radix(size.trim().split(';').next().unwrap_or("0"), 16).context("bad chunk size")?;
            if size == 0 {
                break;
            }
            let mut chunk = vec![0; size];
            reader.read_exact(&mut chunk)?;
            let mut crlf = [0; 2];
            reader.read_exact(&mut crlf)?;
            if !feed(&chunk, &mut pending, line)? {
                return Ok(());
            }
        }
    } else {
        let mut all = Vec::new();
        match length {
            Some(length) => reader.take(length as u64).read_to_end(&mut all)?,
            None => reader.take(64 * 1024 * 1024).read_to_end(&mut all)?,
        };
        if !feed(&all, &mut pending, line)? {
            return Ok(());
        }
    }
    if !pending.is_empty() {
        line(String::from_utf8_lossy(&pending).trim())?;
    }
    Ok(())
}

pub fn ollama_models(url: &str) -> Result<Vec<String>> {
    let mut reader = request(url, "GET", "/api/tags", None)?;
    let (chunked, length) = response_head(&mut reader)?;
    let mut text = String::new();
    body_lines(&mut reader, chunked, length, &mut |line| {
        text.push_str(line);
        Ok(true)
    })?;
    let value: Value = serde_json::from_str(&text).context("unexpected /api/tags answer")?;
    let mut models: Vec<String> = value["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|model| model["name"].as_str().map(String::from))
        .collect();
    models.sort();
    Ok(models)
}

pub fn ollama_chat(
    url: &str,
    model: &str,
    prompt: &str,
    on_text: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<String> {
    let body = json!({"model": model, "stream": true, "messages": [{"role": "user", "content": prompt}]});
    let mut reader = request(url, "POST", "/api/chat", Some(&body))?;
    let (chunked, length) = response_head(&mut reader)?;
    let mut answer = String::new();
    body_lines(&mut reader, chunked, length, &mut |line| {
        if line.is_empty() {
            return Ok(true);
        }
        let event: Value = serde_json::from_str(line).context("unexpected Ollama stream line")?;
        if let Some(error) = event["error"].as_str() {
            bail!("Ollama: {error}");
        }
        if let Some(text) = event["message"]["content"].as_str() {
            answer.push_str(text);
            on_text(text)?;
        }
        Ok(event["done"] != true)
    })?;
    Ok(answer)
}

/// One reply that follows `schema` (JSON text; its key order is the order the model writes the keys in), no
/// streaming, for AssCode's own tool loop when no guard is in between.
pub fn ollama_generate(url: &str, model: &str, prompt: &str, schema: &str) -> Result<String> {
    let schema: &serde_json::value::RawValue = serde_json::from_str(schema).context("invalid reply schema")?;
    let body = format!(
        r#"{{"model":{},"prompt":{},"stream":false,"format":{},"options":{{"temperature":0}},"keep_alive":"60s"{}}}"#,
        json!(model),
        json!(prompt),
        schema.get(),
        if model.starts_with("qwen3") { r#","think":false"# } else { "" }
    );
    let mut reader = request_bytes(url, "POST", "/api/generate", body.as_bytes())?;
    let (chunked, length) = response_head(&mut reader)?;
    let mut text = String::new();
    body_lines(&mut reader, chunked, length, &mut |line| {
        text.push_str(line);
        Ok(true)
    })?;
    let event: Value = serde_json::from_str(&text).context("unexpected Ollama reply")?;
    if let Some(error) = event["error"].as_str() {
        bail!("Ollama: {error}");
    }
    Ok(event["response"].as_str().context("Ollama sent no response")?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_ndjson() {
        let body = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                    e\r\n{\"a\":1}\n{\"b\":2\r\n3\r\n}\n\n\r\n0\r\n\r\n";
        let mut reader = BufReader::new(body.as_bytes());
        let (chunked, length) = response_head(&mut reader).unwrap();
        assert!(chunked && length.is_none());
        let mut lines = Vec::new();
        body_lines(&mut reader, chunked, length, &mut |line| {
            if !line.is_empty() {
                lines.push(line.to_owned());
            }
            Ok(true)
        })
        .unwrap();
        assert_eq!(lines, ["{\"a\":1}", "{\"b\":2}"]);
    }

    /// The direct path other users get: a fake Ollama on an ephemeral loopback port (test only).
    #[test]
    fn streams_a_chat_from_a_fake_ollama() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = String::new();
            let mut buffer = [0u8; 4096];
            let complete = |request: &str| {
                let Some((head, body)) = request.split_once("\r\n\r\n") else { return false };
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|n| n.parse::<usize>().ok());
                length.is_some_and(|length| body.len() >= length)
            };
            while !complete(&request) {
                let read = std::io::Read::read(&mut socket, &mut buffer).unwrap();
                assert!(read > 0, "request ended early: {request}");
                request.push_str(&String::from_utf8_lossy(&buffer[..read]));
            }
            let lines = [
                "{\"message\":{\"content\":\"po\"},\"done\":false}\n",
                "{\"message\":{\"content\":\"ng\"},\"done\":true}\n",
            ];
            let mut body = String::new();
            for line in lines {
                body.push_str(&format!("{:x}\r\n{line}\r\n", line.len()));
            }
            body.push_str("0\r\n\r\n");
            socket
                .write_all(format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{body}").as_bytes())
                .unwrap();
            request
        });
        let mut pieces = Vec::new();
        let answer = ollama_chat(&url, "tiny", "ping", &mut |text| {
            pieces.push(text.to_owned());
            Ok(())
        })
        .unwrap();
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /api/chat HTTP/1.1"));
        assert!(request.contains("\"model\":\"tiny\""));
        assert_eq!(answer, "pong");
        assert_eq!(pieces, ["po", "ng"]);
    }

    #[test]
    fn http_error_is_reported() {
        let body = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nno model\n";
        let error = response_head(&mut BufReader::new(body.as_bytes())).unwrap_err();
        assert!(format!("{error}").contains("404"));
    }
}
