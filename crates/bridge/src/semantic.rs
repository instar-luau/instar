use std::ops;

use crate::{
    CompletionContext, CompletionKind, Documentation, Fit, HintKind, Origin, Parentheses, Range,
    SourceLocation, bridge::bindings, error::Error,
};

/// Inline and expanded renderings of one type or declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Presentation {
    /// Single line for lists and hints.
    pub compact: String,

    /// Multiline text for inspection.
    pub expanded: String,

    /// False for abbreviated or invalid types.
    pub is_complete: bool,
}

/// Declaration and help for a hovered name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hover {
    /// Highlight only the selected name component.
    pub location: SourceLocation,

    /// Declaration or inferred type above the help text.
    pub presentation: String,

    /// Catalog key and fallback declarations.
    pub documentation: Documentation,

    /// Identifies a library or constructor namespace.
    pub is_namespace: bool,

    /// Method takes an implicit `self`.
    pub has_receiver: bool,
}

/// Display, insertion and ranking data for one suggestion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Completion {
    /// Display name; insert `insert_text` instead.
    pub label: String,

    /// Kind of item to insert.
    pub kind: CompletionKind,

    /// Cursor syntax before insertion.
    pub context: CompletionContext,

    /// Candidate can be called.
    pub is_function: bool,

    /// Every overload has an implicit receiver.
    pub has_receiver: bool,

    /// Display type, if available.
    pub presentation: Option<String>,

    /// Request-local type group; zero means equivalence is unknown.
    pub equivalence: usize,

    /// Help sources for this candidate.
    pub documentation: Documentation,

    /// Source text to insert verbatim.
    pub insert_text: String,

    /// Cursor placement after call completion.
    pub parentheses: Parentheses,

    /// Partial name to replace.
    pub replacement: Range,

    /// Index of the first suggestion in this module context.
    pub context_start: usize,

    /// Dot to replace with a colon.
    pub operation: Option<Range>,

    /// Mark as deprecated in the list.
    pub is_deprecated: bool,

    /// Match against the expected type before or after calling.
    pub fit: Fit,

    /// Locality for ranking suggestions.
    pub origin: Origin,
}

/// Caller-visible parameter after receiver removal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Parameter {
    /// Declared name, if available.
    pub name: String,

    /// Byte span in the signature label.
    pub range: ops::Range<usize>,

    /// Original parameter index for documentation lookup.
    pub source_index: u32,

    /// Marks the variadic tail.
    pub is_variadic: bool,
}

/// Call overload with offsets into its displayed signature.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signature {
    /// Single line indexed by `parameters`.
    pub label: String,

    /// Longer form for signature help.
    pub expanded: String,

    /// Help for this overload.
    pub documentation: Documentation,

    /// Colon calls omit the implicit receiver.
    pub parameters: Vec<Parameter>,

    /// Visible argument index under the cursor.
    pub active_parameter: u32,

    /// Overload chosen by Luau.
    pub is_selected: bool,
}

/// Inferred annotation displayed without editing source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hint {
    /// Insertion point and instance key.
    pub location: SourceLocation,

    /// Parameter name, empty for type hints.
    pub name: String,

    /// Inferred type, return pack or parameter type.
    pub presentation: Presentation,

    /// Binding, argument or return annotation.
    pub kind: HintKind,

    /// Literal initializer or argument matching the parameter name.
    pub is_obvious: bool,

    /// Tooltip sources for this hint.
    pub documentation: Documentation,

    /// Original parameter index for metadata lookup.
    pub parameter_index: Option<u32>,
}

impl TryFrom<bindings::NativePresentation> for Presentation {
    type Error = Error;

    fn try_from(value: bindings::NativePresentation) -> Result<Self, Error> {
        validate_text(&value.compact)?;
        validate_text(&value.expanded)?;

        if value.compact.contains(['\n', '\r']) {
            return Err(Error::Native {
                reason: "Inline type text contains a line break.".to_owned(),
            });
        }

        Ok(Self {
            compact: value.compact,
            expanded: value.expanded,
            is_complete: value.is_complete,
        })
    }
}

impl TryFrom<bindings::NativeHover> for Hover {
    type Error = Error;

    fn try_from(value: bindings::NativeHover) -> Result<Self, Error> {
        validate_text(&value.presentation)?;

        let range = value.location.range;

        if (range.start.line, range.start.column) >= (range.end.line, range.end.column) {
            return Err(Error::Native {
                reason: "The hover range is empty or reversed.".to_owned(),
            });
        }

        Ok(Self {
            location: value.location,
            presentation: value.presentation,
            documentation: value.documentation,
            is_namespace: value.is_namespace,
            has_receiver: value.has_receiver,
        })
    }
}

impl TryFrom<bindings::NativeCompletion> for Completion {
    type Error = Error;

    fn try_from(value: bindings::NativeCompletion) -> Result<Self, Error> {
        if value.presentations.len() > 1 {
            return Err(Error::Native {
                reason: "Luau returned multiple type descriptions for one completion.".to_owned(),
            });
        }

        if !matches!(
            value.kind,
            CompletionKind::Property
                | CompletionKind::Binding
                | CompletionKind::Keyword
                | CompletionKind::String
                | CompletionKind::Type
                | CompletionKind::Module
                | CompletionKind::GeneratedFunction
                | CompletionKind::RequirePath
                | CompletionKind::HotComment
        ) {
            return Err(Error::Native {
                reason: "Luau returned an unknown completion kind.".to_owned(),
            });
        }

        if !matches!(
            value.context,
            CompletionContext::Unknown
                | CompletionContext::Expression
                | CompletionContext::Statement
                | CompletionContext::Property
                | CompletionContext::Type
                | CompletionContext::Keyword
                | CompletionContext::String
                | CompletionContext::HotComment
        ) {
            return Err(Error::Native {
                reason: "Luau returned an unknown completion context.".to_owned(),
            });
        }

        if !matches!(
            value.parentheses,
            Parentheses::None | Parentheses::CursorAfter | Parentheses::CursorInside
        ) {
            return Err(Error::Native {
                reason: "Luau returned an unknown cursor position for a completed call.".to_owned(),
            });
        }

        if !matches!(value.fit, Fit::Mismatch | Fit::Value | Fit::Result)
            || !matches!(value.origin, Origin::Module | Origin::External)
        {
            return Err(Error::Native {
                reason: "Unknown type match or origin in completion ranking.".to_owned(),
            });
        }

        let presentation = value.presentations.into_iter().next();

        if value.equivalence != 0 && (presentation.is_none() || !value.is_complete) {
            return Err(Error::Native {
                reason: "Only complete types can be grouped as equivalent completions.".to_owned(),
            });
        }

        if let Some(presentation) = &presentation {
            validate_text(presentation)?;

            if presentation.contains(['\n', '\r']) {
                return Err(Error::Native {
                    reason: "Inline type text contains a line break.".to_owned(),
                });
            }
        }

        Ok(Self {
            label: value.label,
            kind: value.kind,
            context: value.context,
            is_function: value.is_function,
            has_receiver: value.has_receiver,
            presentation,
            equivalence: value.equivalence,
            documentation: value.documentation,
            insert_text: value.insert_text,
            parentheses: value.parentheses,
            replacement: value.replacement,
            context_start: value.context_start,
            operation: value.should_replace_dot.then_some(value.operation),
            is_deprecated: value.is_deprecated,
            fit: value.fit,
            origin: value.origin,
        })
    }
}

impl TryFrom<bindings::NativeSignature> for Signature {
    type Error = Error;

    fn try_from(value: bindings::NativeSignature) -> Result<Self, Error> {
        validate_text(&value.label)?;
        validate_text(&value.expanded)?;

        if value.label.contains(['\n', '\r']) {
            return Err(Error::Native {
                reason: "The signature label contains a line break.".to_owned(),
            });
        }

        let parameters = value
            .parameters
            .into_iter()
            .map(|parameter| {
                let range = parameter.start..parameter.end;

                if range.is_empty() || value.label.get(range.clone()).is_none() {
                    return Err(Error::Native {
                        reason: "Invalid parameter range in the signature.".to_owned(),
                    });
                }

                Ok(Parameter {
                    name: parameter.name,
                    range,
                    source_index: parameter.source_index,
                    is_variadic: parameter.is_variadic,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;

        if parameters
            .first()
            .is_some_and(|parameter| parameter.source_index > 1)
            || parameters.windows(2).any(|pair| {
                pair[0].is_variadic
                    || pair[0].range.end > pair[1].range.start
                    || pair[0].source_index.checked_add(1) != Some(pair[1].source_index)
            })
        {
            return Err(Error::Native {
                reason: "Parameters overlap, skip an index or follow `...`.".to_owned(),
            });
        }

        Ok(Self {
            label: value.label,
            expanded: value.expanded,
            documentation: value.documentation,
            parameters,
            active_parameter: value.active_parameter,
            is_selected: value.is_selected,
        })
    }
}

impl TryFrom<bindings::NativeHint> for Hint {
    type Error = Error;

    fn try_from(value: bindings::NativeHint) -> Result<Self, Error> {
        if !matches!(
            value.kind,
            HintKind::Type | HintKind::Return | HintKind::Parameter
        ) {
            return Err(Error::Native {
                reason: "Luau returned an unknown inlay hint kind.".to_owned(),
            });
        }

        if value.has_parameter_index != (value.kind == HintKind::Parameter)
            || (!value.has_parameter_index && value.parameter_index != 0)
            || value.location.range.start != value.location.range.end
        {
            return Err(Error::Native {
                reason: "Invalid hint position or parameter index.".to_owned(),
            });
        }

        if (value.kind == HintKind::Type && value.presentation.is_pack)
            || (value.kind == HintKind::Return && !value.presentation.is_pack)
        {
            return Err(Error::Native {
                reason: "Expected one binding type or a return type pack.".to_owned(),
            });
        }

        Ok(Self {
            location: value.location,
            name: value.name,
            presentation: value.presentation.try_into()?,
            kind: value.kind,
            is_obvious: value.is_obvious,
            documentation: value.documentation,
            parameter_index: value.has_parameter_index.then_some(value.parameter_index),
        })
    }
}

fn validate_text(value: &str) -> Result<(), Error> {
    if value.is_empty() || value.len() > 32 * 1024 || value.lines().count() > 256 {
        return Err(Error::Native {
            reason: "Display text must be nonempty and fit within 32 KiB and 256 lines.".to_owned(),
        });
    }

    Ok(())
}
