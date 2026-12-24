use std::path::{Path, PathBuf};

use gen_lsp_types::{TextDocumentContentChangeEvent, Uri};
use line_index::LineIndex;

use super::{Encoding, Error, Result};

#[derive(Clone, Debug)]
pub(crate) struct Document {
    pub(crate) uri: Uri,

    pub(crate) version: i32,
}

pub(crate) fn path(uri: &Uri) -> Result<PathBuf> {
    uri.to_file_path()
        .map_err(|()| Error::Invalid(format!("`{uri}` is not a file on this computer.")))
}

pub(crate) fn uri(path: &Path) -> Result<Uri> {
    Uri::from_file_path(path)
        .map_err(|()| Error::Invalid(format!("`{}` has no address.", path.display())))
}

pub(crate) fn change(
    text: &str,
    changes: Vec<TextDocumentContentChangeEvent>,
    encoding: Encoding,
) -> String {
    let mut text = text.to_owned();

    for change in changes {
        match change {
            TextDocumentContentChangeEvent::TextDocumentContentChangePartial(change) => {
                let range = encoding.bytes(&text, &LineIndex::new(&text), change.range);

                text.replace_range(range, &change.text);
            }

            TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(change) => {
                text = change.text;
            }
        }
    }

    text
}
