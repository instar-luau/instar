use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    error::Error as _,
    io, mem,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use process_wrap::tokio::{CommandWrap, KillOnDrop};

#[cfg(windows)]
use process_wrap::tokio::JobObject;

use tokio::{
    io::{AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, BufReader},
    process as asynchronous,
    runtime::Builder,
    sync::watch,
    time,
};

use tokio_util::sync::CancellationToken;

use super::{Error, Sourcemap, Workspace, process};
use crate::settings::resolution::Generator;

const DIAGNOSTIC_LIMIT: usize = 8 * 1024;
const SOURCE_LIMIT: usize = 64 * 1024 * 1024;
const RESTART_DELAY: Duration = Duration::from_secs(1);
const MAXIMUM_RESTART_DELAY: Duration = Duration::from_secs(30);

/// Receives generator diagnostics and lifecycle messages.
pub type GeneratorReporter = Arc<dyn Fn(tracing::Level, &str, &str) + Send + Sync>;

impl Workspace {
    /// Return configured and automatically discovered sourcemap generators.
    #[must_use]
    pub fn generators(&self) -> BTreeSet<Generator> {
        self.scopes
            .borrow()
            .values()
            .filter_map(|scope| scope.configuration.resolve.generator.as_ref())
            .filter(|generator| !generator.command.is_empty())
            .cloned()
            .chain(self.instances.borrow().discovered().cloned())
            .collect()
    }

    /// Obtain a validated sourcemap from the session or a one-shot command.
    ///
    /// # Errors
    /// Returns process failures, invalid sourcemaps, or cancellation.
    pub fn generate(&self, generator: &Generator) -> Result<Arc<Sourcemap>, Error> {
        generate(
            generator,
            self.generation.as_ref(),
            &self.cancellation.borrow(),
        )
    }

    /// Return cached and preseeded sources, including lazily discovered generators.
    #[must_use]
    pub fn generated(&self) -> BTreeMap<Generator, Arc<Sourcemap>> {
        self.instances.borrow().generated()
    }

    /// Seed generated sources and clear cached native instance maps.
    pub fn set_generated(&mut self, sources: BTreeMap<Generator, Arc<Sourcemap>>) {
        self.instances.get_mut().set_generated(sources);
        self.reload_inputs.get_mut().take();
        self.observations.get_mut().take();
    }
}

pub(super) fn generate(
    generator: &Generator,
    session: Option<&Generators>,
    cancellation: &CancellationToken,
) -> Result<Arc<Sourcemap>, Error> {
    if let Some(session) = session {
        return session.source(generator, cancellation);
    }

    let temporary = Generators::new(
        cancellation,
        Arc::new(|level, command, message| {
            tracing::debug!(%level, command, message);
        }),
    );

    let result = temporary.source(generator, cancellation);
    temporary.shutdown()?;

    result
}

/// Session-owned sourcemap producers shared by worker-local workspaces.
#[derive(Clone)]
pub struct Generators {
    registry: Arc<Mutex<Registry>>,
}

impl Generators {
    /// Create a session with cancellation and a source-labeled message callback.
    #[must_use]
    pub fn new(cancellation: &CancellationToken, report: GeneratorReporter) -> Self {
        Self {
            registry: Arc::new(Mutex::new(Registry {
                streams: BTreeMap::new(),
                cancellation: cancellation.child_token(),
                report,
            })),
        }
    }

    /// Create an empty session with the same message callback.
    #[must_use]
    pub fn fork(&self, cancellation: &CancellationToken) -> Self {
        Self::new(cancellation, Arc::clone(&self.registry().report))
    }

    /// Adopt changed snapshots between analysis batches.
    ///
    /// # Errors
    /// Returns cancellation.
    pub fn advance(&self) -> Result<bool, Error> {
        let mut registry = self.registry();
        registry.check()?;
        let mut has_changed = false;

        for stream in registry.streams.values_mut() {
            let output = stream.output.borrow_and_update();

            if let Some(source) = output.source() {
                has_changed |= stream
                    .active
                    .as_ref()
                    .is_none_or(|previous| !Arc::ptr_eq(previous, source) && previous != source);

                stream.active = Some(Arc::clone(source));
            }
        }

        Ok(has_changed)
    }

    /// Capture the active sourcemaps without adopting newer producer output.
    #[must_use]
    pub fn snapshots(&self) -> BTreeMap<Generator, Arc<Sourcemap>> {
        self.registry()
            .streams
            .iter()
            .filter_map(|(generator, stream)| {
                stream
                    .active
                    .as_ref()
                    .map(|source| (generator.clone(), Arc::clone(source)))
            })
            .collect()
    }

    /// Stop all producers and prevent this session from starting new ones.
    ///
    /// # Errors
    /// Returns process cleanup or worker failures after joining every producer.
    pub fn shutdown(&self) -> Result<(), Error> {
        let streams = {
            let mut registry = self.registry();
            registry.cancellation.cancel();

            mem::take(&mut registry.streams)
        };

        let mut failure = None;

        for (_, mut stream) in streams {
            if let Err(error) = stream.join()
                && failure.is_none()
            {
                failure = Some(error);
            }
        }

        failure.map_or(Ok(()), Err)
    }

    fn source(
        &self,
        generator: &Generator,
        cancellation: &CancellationToken,
    ) -> Result<Arc<Sourcemap>, Error> {
        loop {
            process::interrupted(&|| cancellation.is_cancelled())?;

            let (mut output, shutdown) = {
                let mut registry = self.registry();
                registry.check()?;

                let shutdown = registry.cancellation.clone();
                let report = Arc::clone(&registry.report);

                if let Entry::Vacant(entry) = registry.streams.entry(generator.clone()) {
                    entry.insert(Stream::new(generator, shutdown.clone(), report)?);
                }

                let stream = registry
                    .streams
                    .get_mut(generator)
                    .expect("Internal error: generator stream is missing.");

                let mut output = stream.output.clone();
                output.borrow_and_update();

                if let Some(source) = &stream.active {
                    return Ok(Arc::clone(source));
                }

                if let Some(source) = stream.latest()? {
                    stream.active = Some(Arc::clone(&source));

                    return Ok(source);
                }

                (output, shutdown)
            };

            let runtime = Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(Error::Runtime)?;

            runtime.block_on(async {
                tokio::select! {
                    biased;
                    () = cancellation.cancelled() => Err(Error::Cancelled),
                    () = shutdown.cancelled() => Err(Error::Cancelled),
                    result = output.changed() => result.map_err(|error| {
                        failure(&generator.command, io::Error::other(error))
                    }),
                }
            })?;
        }
    }

    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry
            .lock()
            .expect("Internal error: generator registry lock is poisoned.")
    }
}

struct Registry {
    streams: BTreeMap<Generator, Stream>,
    cancellation: CancellationToken,
    report: GeneratorReporter,
}

impl Registry {
    fn check(&self) -> Result<(), Error> {
        process::interrupted(&|| self.cancellation.is_cancelled())
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        self.cancellation.cancel();

        for stream in self.streams.values_mut() {
            if let Err(error) = stream.join() {
                (self.report)(
                    tracing::Level::ERROR,
                    &stream.executable,
                    &diagnostic(&error),
                );
            }
        }
    }
}

struct Stream {
    executable: String,
    active: Option<Arc<Sourcemap>>,
    output: watch::Receiver<Output>,
    thread: Option<JoinHandle<Result<(), Arc<Error>>>>,
}

impl Stream {
    fn new(
        generator: &Generator,
        cancellation: CancellationToken,
        report: GeneratorReporter,
    ) -> Result<Self, Error> {
        let mut command = command(generator)?;

        command
            .command_mut()
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(Error::Runtime)?;

        let executable = generator.command.clone();
        let program = executable.clone();
        let (sender, output) = watch::channel(Output::Starting);

        let thread = thread::Builder::new()
            .spawn(move || {
                runtime.block_on(supervise(
                    command,
                    &program,
                    &sender,
                    &cancellation,
                    &report,
                ))
            })
            .map_err(|source| failure(&executable, source))?;

        Ok(Self {
            executable,
            active: None,
            output,
            thread: Some(thread),
        })
    }

    fn latest(&self) -> Result<Option<Arc<Sourcemap>>, Error> {
        let output = self.output.borrow();

        if let Some(source) = output.source() {
            return Ok(Some(Arc::clone(source)));
        }

        if let Output::Failed { error, .. } = &*output {
            return Err(Error::Generation(Arc::clone(error)));
        }

        if self.thread.as_ref().is_none_or(JoinHandle::is_finished) {
            return Err(failure(
                &self.executable,
                io::Error::other("Generator stopped without a sourcemap."),
            ));
        }

        Ok(None)
    }

    fn join(&mut self) -> Result<(), Error> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };

        thread
            .join()
            .map_err(|panic| {
                let reason = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("Unknown panic payload.");

                failure(
                    &self.executable,
                    io::Error::other(format!("Generator worker panicked. {reason}")),
                )
            })?
            .map_err(Error::Generation)
    }
}

enum Output {
    Starting,
    Ready(Arc<Sourcemap>),

    Failed {
        error: Arc<Error>,
        previous: Option<Arc<Sourcemap>>,
    },
}

impl Output {
    fn source(&self) -> Option<&Arc<Sourcemap>> {
        match self {
            Self::Starting => None,
            Self::Ready(source) => Some(source),
            Self::Failed { previous, .. } => previous.as_ref(),
        }
    }

    fn fail(&mut self, error: &Arc<Error>) {
        *self = Self::Failed {
            error: Arc::clone(error),
            previous: self.source().cloned(),
        };
    }
}

enum Attempt {
    Stopped,
    Retry(Error),
}

async fn supervise(
    mut command: CommandWrap,
    executable: &str,
    output: &watch::Sender<Output>,
    cancellation: &CancellationToken,
    report: &GeneratorReporter,
) -> Result<(), Arc<Error>> {
    let mut delay = RESTART_DELAY;

    while !cancellation.is_cancelled() {
        let started = Instant::now();

        let error = match produce(&mut command, executable, output, cancellation, report).await {
            Ok(Attempt::Stopped) => break,
            Ok(Attempt::Retry(error)) => Arc::new(error),

            Err(error) => {
                let error = Arc::new(error);
                output.send_modify(|state| state.fail(&error));
                report(tracing::Level::ERROR, executable, &diagnostic(&error));

                return Err(error);
            }
        };

        let is_recovering = matches!(*output.borrow(), Output::Failed { .. });
        output.send_modify(|state| state.fail(&error));

        if cancellation.is_cancelled() {
            break;
        }

        if started.elapsed() >= MAXIMUM_RESTART_DELAY {
            delay = RESTART_DELAY;
        }

        let message = {
            let output = output.borrow();
            let diagnostic = diagnostic(&error);

            let availability = if output.source().is_some() {
                "Using the last valid sourcemap."
            } else {
                "No sourcemap is available."
            };

            format!(
                "{diagnostic}\nRestarting in {:.2}s. {availability}",
                delay.as_secs_f64()
            )
        };

        let level = if is_recovering {
            tracing::Level::INFO
        } else {
            tracing::Level::WARN
        };

        report(level, executable, &message);

        tokio::select! {
            biased;
            () = cancellation.cancelled() => break,
            () = time::sleep(delay) => {},
        }

        delay = (delay * 2).min(MAXIMUM_RESTART_DELAY);
    }

    Ok(())
}

async fn produce(
    command: &mut CommandWrap,
    executable: &str,
    output: &watch::Sender<Output>,
    cancellation: &CancellationToken,
    report: &GeneratorReporter,
) -> Result<Attempt, Error> {
    let child = command.spawn();

    let mut child = match child {
        Ok(child) => child,
        Err(source) => return Ok(Attempt::Retry(failure(executable, source))),
    };

    let stdout = child
        .stdout()
        .take()
        .expect("Internal error: generator standard output is not piped.");

    let stderr = child
        .stderr()
        .take()
        .expect("Internal error: generator standard error is not piped.");

    let diagnostics = messages(stderr, executable, report);
    tokio::pin!(diagnostics);
    let mut is_drained = false;
    let mut diagnostic = String::new();

    let result = {
        let snapshots = async {
            let received = snapshots(stdout, executable, output, report).await?;

            let status = child
                .inner_mut()
                .wait()
                .await
                .map_err(|source| failure(executable, source))?;

            if !status.success() || !received {
                return Err(failure(
                    executable,
                    io::Error::other(format!(
                        "Generator exited with {status} without a usable sourcemap."
                    )),
                ));
            }

            Ok(())
        };

        tokio::pin!(snapshots);

        loop {
            tokio::select! {
                biased;

                () = cancellation.cancelled() => break Err(Error::Cancelled),
                result = &mut snapshots => break result,
                result = &mut diagnostics, if !is_drained => {
                    is_drained = true;

                    match result {
                        Ok(message) => diagnostic = message,
                        Err(source) => break Err(failure(executable, source)),
                    }
                },
            }
        }
    };

    process::stop(child.as_mut())
        .await
        .map_err(|source| failure(executable, source))?;

    if !is_drained {
        match diagnostics.await {
            Ok(message) => diagnostic = message,
            Err(source) => return Ok(Attempt::Retry(failure(executable, source))),
        }
    }

    let mut error = match result {
        Ok(()) | Err(Error::Cancelled) => return Ok(Attempt::Stopped),
        Err(error) => error,
    };

    if !diagnostic.is_empty()
        && let Error::Generate { details, .. } = &mut error
    {
        *details = format!("\n{}", diagnostic.trim_end());
    }

    Ok(Attempt::Retry(error))
}

async fn messages(
    stderr: impl AsyncRead + Unpin,
    executable: &str,
    report: &GeneratorReporter,
) -> io::Result<String> {
    let mut reader = BufReader::new(stderr);
    let mut line = Vec::new();
    let mut diagnostic = Vec::new();

    loop {
        let contents = reader.fill_buf().await?;

        let count = contents
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(contents.len(), |index| index + 1);

        let is_complete = count != 0 && contents[count - 1] == b'\n';
        retain(&mut line, &contents[..count]);
        reader.consume(count);

        if is_complete || (count == 0 && !line.is_empty()) {
            if line.last() == Some(&b'\n') {
                line.pop();

                if line.last() == Some(&b'\r') {
                    line.pop();
                }
            }

            report(
                tracing::Level::INFO,
                executable,
                &String::from_utf8_lossy(&line),
            );

            retain(&mut diagnostic, &line);
            retain(&mut diagnostic, b"\n");
            line.clear();
        }

        if count == 0 {
            break;
        }
    }

    Ok(String::from_utf8_lossy(&diagnostic).into_owned())
}

fn retain(output: &mut Vec<u8>, contents: &[u8]) {
    output.extend_from_slice(&contents[contents.len().saturating_sub(DIAGNOSTIC_LIMIT)..]);
    output.drain(..output.len().saturating_sub(DIAGNOSTIC_LIMIT));
}

async fn snapshots(
    stdout: impl AsyncRead + Unpin,
    executable: &str,
    output: &watch::Sender<Output>,
    report: &GeneratorReporter,
) -> Result<bool, Error> {
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut received = false;

    loop {
        let length = (&mut reader)
            .take((SOURCE_LIMIT + 1 - line.len()) as u64)
            .read_line(&mut line)
            .await
            .map_err(|source| failure(executable, source))?;

        if length == 0 {
            return Ok(received);
        }

        if line.len() > SOURCE_LIMIT {
            return Err(failure(
                executable,
                io::Error::other("Sourcemap exceeds 64 MiB."),
            ));
        }

        if line.trim().is_empty() {
            line.clear();
            continue;
        }

        let mut source = serde_json::from_str(&line);

        if source.as_ref().is_err_and(serde_json::Error::is_eof) {
            (&mut reader)
                .take((SOURCE_LIMIT + 1 - line.len()) as u64)
                .read_to_string(&mut line)
                .await
                .map_err(|source| failure(executable, source))?;

            if line.len() > SOURCE_LIMIT {
                return Err(failure(
                    executable,
                    io::Error::other("Sourcemap exceeds 64 MiB."),
                ));
            }

            source = serde_json::from_str(&line);
        }

        let source = Arc::new(source.map_err(|source| Error::GeneratedData {
            executable: executable.to_owned(),
            source,
        })?);

        received = true;
        line.clear();

        if matches!(
            output.send_replace(Output::Ready(source)),
            Output::Failed { .. }
        ) {
            report(
                tracing::Level::INFO,
                executable,
                "Sourcemap generation recovered.",
            );
        }
    }
}

fn command(generator: &Generator) -> Result<CommandWrap, Error> {
    let executable = generator.command.as_str();

    if executable.trim().is_empty() {
        return Err(failure(
            executable,
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected a nonempty executable.",
            ),
        ));
    }

    let program = if Path::new(executable).components().count() > 1 {
        generator.directory.join(executable)
    } else {
        PathBuf::from(executable)
    };

    let mut command = asynchronous::Command::new(program);

    command
        .args(&generator.arguments)
        .current_dir(&generator.directory)
        .stdin(Stdio::null());

    let mut command = CommandWrap::from(command);
    command.wrap(KillOnDrop);

    #[cfg(windows)]
    command.wrap(JobObject);

    Ok(command)
}

fn diagnostic(error: &Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();

    while let Some(error) = cause {
        message.push('\n');
        message.push_str(&error.to_string());
        cause = error.source();
    }

    message
}

fn failure(executable: &str, source: io::Error) -> Error {
    Error::Generate {
        executable: executable.to_owned(),
        source,
        details: String::new(),
    }
}
