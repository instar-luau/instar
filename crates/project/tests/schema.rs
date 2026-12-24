//! Schema of the settings, which is published for editors.

use std::{error::Error, path::Path};

use instar_fixtures::expect;
use instar_project::schema;

#[test]
fn schema_is_recorded() -> Result<(), Box<dyn Error>> {
    let output = format!("{}\n", serde_json::to_string_pretty(&schema())?);

    expect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/schema.json"),
        &output,
    )
}
