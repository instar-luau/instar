use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead as _, BufReader, Write as _},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    thread,
};

use flate2::{Compression, write::GzEncoder};

#[derive(Clone)]
pub(crate) struct Site {
    pub(crate) address: String,
    files: Arc<Mutex<HashMap<String, String>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Site {
    pub(crate) fn new() -> io::Result<Self> {
        let mut files = HashMap::new();

        for name in [
            "roblox/none.d.luau",
            "roblox/local.d.luau",
            "roblox/plugin.d.luau",
            "roblox/roblox.d.luau",
            "roblox/metadata.json",
            "roblox/documentation.json",
            "luau/documentation.json",
        ] {
            let text = fs::read_to_string(Path::new("tests/fixtures/site").join(name))?;
            files.insert(name.to_owned(), text);
        }

        let listener = TcpListener::bind("127.0.0.1:0")?;

        let site = Self {
            address: format!("http://{}", listener.local_addr()?),
            files: Arc::new(Mutex::new(files)),
            requests: Arc::default(),
        };

        let server = site.clone();

        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let server = server.clone();
                thread::spawn(move || server.answer(&stream));
            }
        });

        Ok(site)
    }

    pub(crate) fn replace(&self, name: &str, text: &str) {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), text.to_owned());
    }

    pub(crate) fn remove(&self, name: &str) {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name);
    }

    pub(crate) fn requests(&self) -> Vec<String> {
        let mut requests: Vec<_> = self
            .requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .split_off(0);

        requests.sort_unstable();

        requests
    }

    fn answer(&self, mut stream: &TcpStream) -> io::Result<()> {
        let mut lines = BufReader::new(stream).lines();

        while let Some(line) = lines.next().transpose()? {
            let name = line
                .split(' ')
                .nth(1)
                .unwrap_or_default()
                .trim_start_matches('/')
                .to_owned();

            let mut is_compressed = false;

            for header in lines.by_ref() {
                let header = header?;

                if header.is_empty() {
                    break;
                }

                is_compressed |= header.eq_ignore_ascii_case("accept-encoding: gzip");
            }

            let text = self
                .files
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&name)
                .cloned();

            self.requests
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(name);

            let Some(text) = text else {
                stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")?;
                continue;
            };

            let (encoding, body) = if is_compressed {
                let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
                encoder.write_all(text.as_bytes())?;

                ("Content-Encoding: gzip\r\n", encoder.finish()?)
            } else {
                ("", text.into_bytes())
            };

            write!(
                stream,
                "HTTP/1.1 200 OK\r\n{encoding}Content-Length: {}\r\n\r\n",
                body.len()
            )?;

            stream.write_all(&body)?;
        }

        Ok(())
    }
}
