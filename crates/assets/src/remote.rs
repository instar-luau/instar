use std::{io::Read as _, time::Duration};

use flate2::read::GzDecoder;

use reqwest::{
    Client, Response,
    header::{ACCEPT_ENCODING, CONTENT_ENCODING},
};

use tokio::runtime::Builder;

use super::{
    Error, profile,
    source::{Source, level},
};

#[derive(Clone)]
pub(crate) struct Remote(String);

impl Remote {
    pub(crate) fn new(address: impl Into<String>) -> Self {
        Self(address.into())
    }

    pub(crate) fn fetch(&self, source: Source) -> Result<String, Error> {
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(Error::Runtime)?;

        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            .build()
            .map_err(|source| Error::Download {
                address: self.0.clone(),
                source,
            })?;

        match source {
            Source::Documentation(_) => runtime.block_on(self.get(&client, source.path())),

            Source::Profile(security) => {
                let level = level(security);
                let declarations = format!("roblox/{level}.d.luau");

                let (metadata, declarations) = runtime.block_on(async {
                    tokio::try_join!(
                        self.get(&client, "roblox/metadata.json"),
                        self.get(&client, &declarations),
                    )
                })?;

                profile::condense(level, &metadata, &declarations)
            }
        }
    }

    async fn get(&self, client: &Client, name: &str) -> Result<String, Error> {
        let address = format!("{}/{name}", self.0);

        let failure = |source| Error::Download {
            address: address.clone(),
            source,
        };

        let response = client
            .get(&address)
            .header(ACCEPT_ENCODING, "gzip")
            .send()
            .await
            .and_then(Response::error_for_status)
            .map_err(failure)?;

        let is_compressed = response
            .headers()
            .get(CONTENT_ENCODING)
            .is_some_and(|encoding| encoding == "gzip");

        let contents = response.bytes().await.map_err(failure)?;
        let mut text = String::new();

        if is_compressed {
            GzDecoder::new(contents.as_ref()).read_to_string(&mut text)
        } else {
            contents.as_ref().read_to_string(&mut text)
        }
        .map_err(|source| Error::Encoding { address, source })?;

        Ok(text)
    }
}
