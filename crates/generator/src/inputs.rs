use std::{collections::BTreeMap, env, time::Duration};

use reqwest::{Client, Response, header::USER_AGENT};
use serde::Deserialize;
use tokio::{runtime::Builder, task::JoinSet};

use super::{Error, guides::SOURCES};

const TRACKER: &str = "https://raw.githubusercontent.com/MaximumADHD/Roblox-Client-Tracker/roblox";

const TREE: &str = "https://api.github.com/repos/Roblox/creator-docs/git/trees/main?recursive=1";

const ARTICLES: &str = "content/en-us/reference/engine/";

const SIMULTANEOUS_DOWNLOADS: usize = 16;

/// Files that types and documentation come from.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// Classes and enumerations of the engine, as JSON.
    pub dump: String,

    /// Types that the engine adds to Luau.
    pub declarations: String,

    /// Documentation of Roblox Studio, as JSON.
    pub documentation: String,

    /// Reference pages in YAML, by paths such as `classes/Part.yaml`.
    pub articles: BTreeMap<String, String>,

    /// Pages about Luau in Markdown, by address.
    pub guides: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Tree {
    sha: String,
    truncated: bool,

    #[serde(rename = "tree")]
    files: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    path: String,
}

impl Inputs {
    /// Downloads the newest files.
    ///
    /// # Errors
    /// A file is unavailable.
    pub fn download() -> Result<Self, Error> {
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(Error::Runtime)?;

        runtime.block_on(async {
            let client = Client::builder()
                .connect_timeout(Duration::from_secs(30))
                .read_timeout(Duration::from_secs(60))
                .build()
                .map_err(|source| Error::Download {
                    address: TRACKER.to_owned(),
                    source,
                })?;

            let (dump, declarations, documentation, articles, guides) = tokio::try_join!(
                get(&client, format!("{TRACKER}/Full-API-Dump.json")),
                get(&client, format!("{TRACKER}/LuauTypes.d.luau")),
                get(&client, format!("{TRACKER}/api-docs/en-us.json")),
                articles(&client),
                guides(&client),
            )?;

            Ok(Self {
                dump,
                declarations,
                documentation,
                articles,
                guides,
            })
        })
    }
}

async fn articles(client: &Client) -> Result<BTreeMap<String, String>, Error> {
    let tree: Tree = serde_json::from_str(&get(client, TREE.to_owned()).await?)
        .map_err(|error| Error::input(TREE, &error))?;

    if tree.truncated {
        return Err(Error::input(TREE, "The list of files is incomplete."));
    }

    let files = tree.files.into_iter().filter_map(|file| {
        let name = file.path.strip_prefix(ARTICLES)?;
        let (category, page) = name.split_once('/')?;

        let is_article = matches!(
            category,
            "classes" | "datatypes" | "enums" | "globals" | "libraries"
        ) && page.strip_suffix(".yaml").is_some();

        let address = format!(
            "https://raw.githubusercontent.com/Roblox/creator-docs/{}/{}",
            tree.sha, file.path
        );

        is_article.then(|| (name.to_owned(), address))
    });

    all(client, files).await
}

async fn guides(client: &Client) -> Result<BTreeMap<String, String>, Error> {
    let files = SOURCES
        .iter()
        .map(|(link, address)| ((*link).to_owned(), (*address).to_owned()));

    all(client, files).await
}

async fn all(
    client: &Client,
    mut files: impl Iterator<Item = (String, String)>,
) -> Result<BTreeMap<String, String>, Error> {
    let mut downloads = JoinSet::new();
    let mut texts = BTreeMap::new();

    loop {
        while downloads.len() < SIMULTANEOUS_DOWNLOADS
            && let Some((name, address)) = files.next()
        {
            let client = client.clone();

            downloads.spawn(async move { Ok::<_, Error>((name, get(&client, address).await?)) });
        }

        let Some(download) = downloads.join_next().await else {
            return Ok(texts);
        };

        let (name, text) = download.map_err(|error| Error::Mismatch(error.to_string()))??;
        texts.insert(name, text);
    }
}

async fn get(client: &Client, address: String) -> Result<String, Error> {
    let mut request = client.get(&address).header(USER_AGENT, "instar");

    if address.starts_with("https://api.github.com/")
        && let Ok(token) = env::var("GITHUB_TOKEN")
    {
        request = request.bearer_auth(token);
    }

    let response = request.send().await.and_then(Response::error_for_status);

    match response {
        Ok(response) => response.text().await,
        Err(error) => Err(error),
    }
    .map_err(|source| Error::Download { address, source })
}
