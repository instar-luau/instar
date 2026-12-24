use std::{
    fmt::Write as _,
    fs,
    io::{self, Cursor, Read},
    path::Path,
};

use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};

use zed_extension_api::{
    self as zed, Architecture, GithubRelease, GithubReleaseOptions, LanguageServerId,
    LanguageServerInstallationStatus as Status, Os, Result,
    http_client::{HttpMethod, HttpRequest, RedirectPolicy},
};

const REPOSITORY: &str = "instar-luau/instar";
const MAXIMUM_ARCHIVE: usize = 64 * 1024 * 1024;
const MAXIMUM_EXECUTABLE: u64 = 128 * 1024 * 1024;

pub(super) fn executable(server: &LanguageServerId) -> Result<String> {
    let (target, suffix, filename) = match zed::current_platform() {
        (Os::Windows, Architecture::X8664) => ("x86_64-pc-windows-msvc", "zip", "instar.exe"),
        (Os::Windows, Architecture::Aarch64) => ("aarch64-pc-windows-msvc", "zip", "instar.exe"),
        (Os::Linux, Architecture::X8664) => ("x86_64-unknown-linux-gnu", "tar.gz", "instar"),
        (Os::Linux, Architecture::Aarch64) => ("aarch64-unknown-linux-gnu", "tar.gz", "instar"),
        (Os::Mac, Architecture::X8664) => ("x86_64-apple-darwin", "tar.gz", "instar"),
        (Os::Mac, Architecture::Aarch64) => ("aarch64-apple-darwin", "tar.gz", "instar"),
        _ => return Err("No Instar release for this platform. Install Instar on PATH.".to_owned()),
    };

    zed::set_language_server_installation_status(server, &Status::CheckingForUpdate);

    let release = match zed::latest_github_release(
        REPOSITORY,
        GithubReleaseOptions {
            require_assets: true,
            pre_release: false,
        },
    ) {
        Ok(release) => release,

        Err(error) => {
            zed::set_language_server_installation_status(server, &Status::None);

            return installed(filename).ok_or(error);
        }
    };

    let destination = format!("server/{}/{filename}", release.version);

    let result = if Path::new(&destination).is_file() {
        Ok(())
    } else {
        install(
            server,
            &release,
            &format!("instar-cli-{target}.{suffix}"),
            filename,
            &destination,
        )
    };

    let status = match &result {
        Ok(()) => Status::None,
        Err(error) => Status::Failed(error.clone()),
    };

    zed::set_language_server_installation_status(server, &status);
    result?;

    for entry in fs::read_dir("server")
        .map_err(|error| error.to_string())?
        .flatten()
    {
        if entry.file_name().to_str() != Some(release.version.as_str()) {
            let path = entry.path();
            drop(fs::remove_dir_all(&path).or_else(|_| fs::remove_file(&path)));
        }
    }

    Ok(destination)
}

fn installed(filename: &str) -> Option<String> {
    fs::read_dir("server")
        .ok()?
        .flatten()
        .map(|entry| entry.path().join(filename))
        .filter(|path| path.is_file())
        .map(|path| {
            (
                fs::metadata(&path)
                    .and_then(|metadata| metadata.modified())
                    .ok(),
                path,
            )
        })
        .max()
        .map(|(_, path)| path)
        .and_then(|path| path.to_str().map(str::to_owned))
}

fn install(
    server: &LanguageServerId,
    release: &GithubRelease,
    name: &str,
    filename: &str,
    destination: &str,
) -> Result<()> {
    let asset = |name: &str| {
        release.assets.iter().find(|asset| asset.name == name).ok_or_else(|| {
            format!("Instar {} has no {name} asset. Install Instar on PATH or use a release with this archive.", release.version)
        })
    };

    let archive = asset(name)?;
    let checksum = asset(&format!("{name}.sha256"))?;

    zed::set_language_server_installation_status(server, &Status::Downloading);
    let checksum = download(&checksum.download_url, 1024)?;
    let contents = download(&archive.download_url, MAXIMUM_ARCHIVE)?;
    verify(&contents, &checksum, name)?;

    let executable = extract(&contents, name, filename)
        .map_err(|error| format!("Could not unpack {name}: {error}"))?;

    if let Some(directory) = Path::new(destination).parent() {
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    }

    let staging = format!("{destination}.download");

    let result = (|| {
        fs::write(&staging, executable).map_err(|error| error.to_string())?;
        zed::make_file_executable(&staging)?;

        fs::rename(&staging, destination).map_err(|error| error.to_string())
    })();

    if result.is_err() {
        drop(fs::remove_file(staging));
    }

    result
}

fn download(url: &str, limit: usize) -> Result<Vec<u8>> {
    let stream = HttpRequest::builder()
        .method(HttpMethod::Get)
        .url(url)
        .redirect_policy(RedirectPolicy::FollowLimit(5))
        .build()?
        .fetch_stream()?;

    let mut contents = Vec::new();

    while let Some(chunk) = stream.next_chunk()? {
        if chunk.len() > limit - contents.len() {
            return Err(format!("Instar release download exceeds {limit} bytes."));
        }

        contents.extend_from_slice(&chunk);
    }

    Ok(contents)
}

fn verify(contents: &[u8], checksum: &[u8], name: &str) -> Result<()> {
    let checksum = str::from_utf8(checksum).map_err(|error| error.to_string())?;
    let mut fields = checksum.split_ascii_whitespace();
    let expected = fields.next().unwrap_or_default();
    let filename = fields.next().unwrap_or_default().trim_start_matches('*');

    let mut actual = String::with_capacity(64);

    for byte in Sha256::digest(contents) {
        write!(actual, "{byte:02x}").map_err(|error| error.to_string())?;
    }

    if filename != name || fields.next().is_some() || !actual.eq_ignore_ascii_case(expected) {
        return Err(format!("Instar archive checksum mismatch for {name}."));
    }

    Ok(())
}

fn extract(contents: &[u8], archive: &str, filename: &str) -> io::Result<Vec<u8>> {
    let mut executable = None;

    if Path::new(archive)
        .extension()
        .is_some_and(|extension| extension == "zip")
    {
        let mut zip = zip::ZipArchive::new(Cursor::new(contents))?;

        for index in 0..zip.len() {
            let entry = zip.by_index(index)?;

            if entry.is_file()
                && entry
                    .enclosed_name()
                    .is_some_and(|path| path.file_name().is_some_and(|name| name == filename))
            {
                read_executable(&mut executable, entry)?;
            }
        }
    } else {
        let mut tar = tar::Archive::new(GzDecoder::new(contents));

        for entry in tar.entries()? {
            let entry = entry?;

            if entry.header().entry_type().is_file()
                && entry
                    .path()?
                    .file_name()
                    .is_some_and(|name| name == filename)
            {
                read_executable(&mut executable, entry)?;
            }
        }
    }

    executable
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("Missing {filename}")))
}

fn read_executable(executable: &mut Option<Vec<u8>>, entry: impl Read) -> io::Result<()> {
    if executable.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Multiple Instar executables",
        ));
    }

    let mut contents = Vec::new();

    entry
        .take(MAXIMUM_EXECUTABLE + 1)
        .read_to_end(&mut contents)?;

    if contents.is_empty() || contents.len() as u64 > MAXIMUM_EXECUTABLE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Expected an Instar executable of 1 to {MAXIMUM_EXECUTABLE} bytes"),
        ));
    }

    *executable = Some(contents);

    Ok(())
}
