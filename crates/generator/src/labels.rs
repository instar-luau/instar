use std::collections::BTreeMap;

use super::{
    annotations::{Annotations, optional},
    api::{Class, Kind, Member, Parameter},
    articles::Article,
};

/// Uses the types of the reference pages, which say more than those of the API dump.
pub(crate) fn refine(
    classes: &mut [Class],
    articles: &BTreeMap<&str, Article>,
    annotations: &Annotations<'_>,
) {
    for class in classes {
        let article = articles.get(format!("classes/{}.yaml", class.name).as_str());

        for member in &mut class.members {
            if let Some(described) = article.and_then(|article| article.member(&member.name)) {
                describe(member, described, annotations);
            }

            if let Kind::Function(signature) = &mut member.kind {
                signature.parameters.iter_mut().for_each(identify);
            }
        }
    }
}

fn describe(member: &mut Member, article: &Article, annotations: &Annotations<'_>) {
    let refine = |annotation: &mut String, article: &Article| {
        let Some(label) = &article.annotation else {
            return;
        };

        if let Some(known) = annotations.known(label) {
            *annotation = if annotation.ends_with('?') {
                optional(&known)
            } else {
                known
            };
        } else {
            tracing::warn!(article.name, label, "Nothing declares this type.");
        }
    };

    let describe = |parameters: &mut [Parameter]| {
        let articles = article.parameters.as_deref().unwrap_or_default();

        if articles.len() == parameters.len() {
            for (parameter, article) in parameters.iter_mut().zip(articles) {
                refine(&mut parameter.annotation, article);
            }
        }
    };

    match &mut member.kind {
        Kind::Property(annotation) => refine(annotation, article),
        Kind::Event(parameters) => describe(parameters),

        Kind::Function(signature) | Kind::Callback(signature) => {
            describe(&mut signature.parameters);

            let articles = article.returns.as_deref().unwrap_or_default();

            if articles.len() == signature.returns.len() {
                for (annotation, article) in signature.returns.iter_mut().zip(articles) {
                    refine(annotation, article);
                }
            }
        }
    }
}

/// Parameters such as `userId` take numbers too, though both sources only say `User`.
fn identify(parameter: &mut Parameter) {
    if parameter.annotation == "User" && parameter.name.ends_with("Id") {
        "number | User".clone_into(&mut parameter.annotation);
    }
}
