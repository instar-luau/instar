use std::{
    collections::{BTreeMap, HashMap, HashSet},
    mem,
};

use instar_assets::is_symbol;
use instar_types::Builtin;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::{Error, Inputs, articles::Article, guides, markdown};

const REFERENCE: &str = "https://create.roblox.com/docs/reference/engine";

pub(crate) type Documents = BTreeMap<String, Document>;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Document {
    #[serde(rename = "documentation", skip_serializing_if = "String::is_empty")]
    pub(crate) text: String,

    #[serde(rename = "params", skip_serializing_if = "Vec::is_empty")]
    parameters: Vec<Parameter>,

    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    overloads: BTreeMap<String, String>,

    #[serde(skip_serializing_if = "Vec::is_empty")]
    returns: Vec<String>,

    #[serde(rename = "code_sample", skip_serializing)]
    sample: String,

    #[serde(rename = "learn_more_link", skip_serializing)]
    link: String,

    #[serde(skip)]
    base: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct Parameter {
    name: String,

    #[serde(rename = "documentation")]
    symbol: String,
}

struct Page<'article> {
    article: &'article Article,
    link: String,
}

pub(crate) fn assemble(
    inputs: &Inputs,
    articles: &BTreeMap<&str, Article>,
    builtins: &[Builtin],
    declared: &HashSet<(bool, String)>,
) -> Result<Documents, Error> {
    let mut documents: Documents = serde_json::from_str(&inputs.documentation)
        .map_err(|error| Error::input("Studio documentation", &error))?;

    for (symbol, pages) in pages(articles) {
        for page in pages {
            add(&mut documents, &symbol, &page);
        }
    }

    let mut documents = rename(documents, &moves(builtins, declared));
    let mut combined = guides::read(&inputs.guides, builtins)?;

    for (symbol, document) in mem::take(&mut documents) {
        combined.entry(symbol).or_default().replace(document);
    }

    for (symbol, target) in guides::ADDITIONS {
        combined
            .entry((*symbol).to_owned())
            .or_insert_with(|| Document {
                text: (*target).to_owned(),
                ..Document::default()
            });
    }

    let missing: HashSet<_> = builtins
        .iter()
        .map(|builtin| builtin.documentation.as_str())
        .filter(|symbol| !symbol.is_empty() && !combined.contains_key(*symbol))
        .collect();

    if !missing.is_empty() {
        let mut missing: Vec<_> = missing.into_iter().collect();
        missing.sort_unstable();

        return Err(Error::Mismatch(format!(
            "Nothing documents {}.",
            missing.join(", ")
        )));
    }

    combined
        .par_iter()
        .map(|(symbol, document)| Ok((symbol.clone(), document.finish(symbol, &combined)?)))
        .collect()
}

impl Document {
    pub(crate) fn new(text: String, link: String) -> Self {
        Self {
            text,
            link,
            ..Self::default()
        }
    }

    fn replace(&mut self, other: Self) {
        fn replace<Value: Default + PartialEq>(value: &mut Value, other: Value) {
            if other != Value::default() {
                *value = other;
            }
        }

        replace(&mut self.text, other.text);
        replace(&mut self.overloads, other.overloads);
        replace(&mut self.returns, other.returns);
        replace(&mut self.sample, other.sample);
        replace(&mut self.link, other.link);
        replace(&mut self.base, other.base);

        if !other.parameters.is_empty() {
            self.parameters = other.parameters;
        }
    }

    fn finish(&self, symbol: &str, documents: &Documents) -> Result<Self, Error> {
        let reference = is_symbol(&self.text).then_some(&self.text);

        for target in self.returns.iter().chain(reference) {
            resolve(target, documents)
                .ok_or_else(|| Error::Mismatch(format!("`{symbol}` needs `{target}`.")))?;
        }

        if reference.is_some() {
            return Ok(Self {
                text: self.text.clone(),
                ..Self::default()
            });
        }

        let base = if self.base.is_empty() {
            &self.link
        } else {
            &self.base
        };

        Ok(Self {
            text: markdown::write(&self.text, base, &self.sample, &self.link)
                .map_err(|error| Error::input(symbol, &error))?,

            parameters: self.parameters.clone(),
            overloads: self.overloads.clone(),
            returns: self.returns.clone(),
            ..Self::default()
        })
    }
}

fn resolve<'text>(mut symbol: &'text str, documents: &'text Documents) -> Option<&'text Document> {
    for _ in documents {
        let document = documents.get(symbol)?;

        if !is_symbol(&document.text) {
            return Some(document);
        }

        symbol = &document.text;
    }

    None
}

fn pages<'article>(
    articles: &'article BTreeMap<&str, Article>,
) -> BTreeMap<String, Vec<Page<'article>>> {
    let mut pages: BTreeMap<String, Vec<Page<'_>>> = BTreeMap::new();

    let mut insert = |symbol: String, article, link| {
        pages
            .entry(symbol)
            .or_default()
            .push(Page { article, link });
    };

    for (path, article) in articles {
        let link = format!("{REFERENCE}/{}", path.trim_end_matches(".yaml"));
        let category = path.split('/').next().unwrap_or_default();

        let namespace = match category {
            "classes" | "datatypes" => "globaltype",
            "enums" => "enum",
            _ => "global",
        };

        if category != "globals" {
            insert(
                format!("@roblox/{namespace}/{}", article.name),
                article,
                link.clone(),
            );
        }

        if category == "datatypes" {
            insert(
                format!("@roblox/global/{}", article.name),
                article,
                link.clone(),
            );
        }

        let instance = [
            &article.properties,
            &article.methods,
            &article.events,
            &article.callbacks,
            &article.items,
        ];

        let library = [
            &article.constructors,
            &article.constants,
            &article.functions,
        ];

        let library_namespace = if category == "datatypes" {
            "global"
        } else {
            namespace
        };

        let members = instance
            .into_iter()
            .flatten()
            .map(|member| (namespace, member))
            .chain(
                library
                    .into_iter()
                    .flatten()
                    .map(|member| (library_namespace, member)),
            );

        for (namespace, member) in members {
            insert(
                format!("@roblox/{namespace}/{}", member.name.replace(':', ".")),
                member,
                format!("{link}#{}", member.member_name().trim_end_matches("()")),
            );
        }
    }

    pages
}

fn add(documents: &mut Documents, symbol: &str, page: &Page<'_>) {
    let overloads: Vec<_> = documents
        .get(symbol)
        .map_or_default(|document| document.overloads.values().cloned().collect());

    if overloads.is_empty() {
        enrich(documents, symbol, page);
    }

    for overload in overloads {
        let has_same_parameters = documents.get(&overload).is_some_and(|document| {
            document
                .parameters
                .iter()
                .map(|parameter| &parameter.name)
                .filter(|name| *name != "self")
                .eq(page
                    .article
                    .parameters
                    .iter()
                    .flatten()
                    .map(|parameter| &parameter.name))
        });

        if has_same_parameters {
            enrich(documents, &overload, page);
        }
    }
}

fn enrich(documents: &mut Documents, symbol: &str, page: &Page<'_>) {
    let mut document = documents.remove(symbol).unwrap_or_default();
    let text = markdown::render(page.article.text());

    if !text.is_empty() {
        document.text = text;
        document.link.clone_from(&page.link);
    }

    let mut describe = |symbol: &str, article: &Article| {
        documents.insert(
            symbol.to_owned(),
            Document {
                text: markdown::render(article.text()),
                base: page.link.clone(),
                ..Document::default()
            },
        );
    };

    if let Some(parameters) = &page.article.parameters {
        if document.parameters.is_empty() {
            let receiver = page.article.name.contains(':').then_some("self");
            let names = parameters.iter().map(|parameter| parameter.name.as_str());

            document.parameters = receiver
                .into_iter()
                .chain(names)
                .enumerate()
                .map(|(index, name)| Parameter {
                    name: name.to_owned(),
                    symbol: format!("{symbol}/param/{index}"),
                })
                .collect();

            if receiver.is_some() {
                describe(&format!("{symbol}/param/0"), &Article::default());
            }
        }

        for parameter in parameters {
            for known in &document.parameters {
                if known.name == parameter.name {
                    describe(&known.symbol, parameter);
                }
            }
        }
    }

    if let Some(returns) = &page.article.returns {
        document.returns = (0..returns.len())
            .map(|index| format!("{symbol}/return/{index}"))
            .collect();

        for (symbol, returned) in document.returns.iter().zip(returns) {
            describe(symbol, returned);
        }
    }

    documents.insert(symbol.to_owned(), document);
}

fn moves<'builtin>(
    builtins: &'builtin [Builtin],
    declared: &HashSet<(bool, String)>,
) -> HashMap<String, &'builtin str> {
    builtins
        .iter()
        .filter(|builtin| {
            !builtin.is_member && !declared.contains(&(builtin.is_type, builtin.name.clone()))
        })
        .filter_map(|builtin| {
            let name = builtin.documentation.strip_prefix("@luau/")?;

            Some((format!("@roblox/{name}"), builtin.documentation.as_str()))
        })
        .collect()
}

fn rename(documents: Documents, moves: &HashMap<String, &str>) -> Documents {
    let renamed = |symbol: &str| -> Option<String> {
        if !symbol.starts_with("@roblox/") {
            return None;
        }

        let mut owner = symbol;

        loop {
            if let Some(target) = moves.get(owner) {
                return Some(format!("{target}{}", &symbol[owner.len()..]));
            }

            owner = &owner[..owner.rfind(['.', '/'])?];
        }
    };

    let update = |symbol: &mut String| {
        if let Some(target) = renamed(symbol) {
            *symbol = target;
        }
    };

    let known: HashSet<_> = documents.keys().cloned().collect();
    let mut result = Documents::new();

    for (mut symbol, mut document) in documents {
        if let Some(target) = renamed(&symbol) {
            if known.contains(&target) {
                continue;
            }

            symbol = target;
        }

        update(&mut document.text);
        document.returns.iter_mut().for_each(update);
        document.overloads.values_mut().for_each(update);

        for parameter in &mut document.parameters {
            update(&mut parameter.symbol);
        }

        result.insert(symbol, document);
    }

    result
}
