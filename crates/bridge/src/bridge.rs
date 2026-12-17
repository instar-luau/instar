#[cxx::bridge(namespace = "instar::luau")]
pub(crate) mod bindings {
    #[derive(Debug)]
    enum Mode {
        NoCheck,
        NonStrict,
        Strict,
    }

    struct Configuration {
        mode: Mode,
        globals: Vec<String>,
        environment: Text,
        flags: Vec<Flag>,
        locations: Vec<Location>,
        should_report_type_errors: bool,
    }

    #[derive(Clone, Debug)]
    struct Language {
        mode: Mode,
        globals: Vec<String>,
        aliases: Vec<Alias>,
        should_report_type_errors: bool,
    }

    #[derive(Clone, Debug)]
    struct Alias {
        name: String,
        value: String,
        configuration: String,
    }

    enum FlagKind {
        Boolean,
        Integer,
    }

    struct Flag {
        name: String,
        kind: FlagKind,
        is_enabled: bool,
        integer: i32,
    }

    struct BuiltinFlags<'flags> {
        settings: &'flags [Flag],
        scoped: &'flags [Flag],
    }

    /// Builtin paired with its documentation key.
    #[derive(Clone, Debug)]
    pub struct Builtin {
        /// Qualified name, such as `math.floor`.
        name: String,

        /// Luau catalog key, empty if undocumented.
        documentation: String,

        /// Distinguishes types from identically named values.
        is_type: bool,

        /// True for members such as `floor` in `math.floor`.
        is_member: bool,

        /// Belongs to the type-function environment.
        is_type_function: bool,
    }

    struct Definition {
        name: String,

        #[cxx_name = "namespace_name"]
        namespace: String,

        source: String,
    }

    struct Property {
        name: String,
        can_read: bool,
        can_write: bool,
    }

    struct Class {
        name: String,
        is_service: bool,
        is_creatable: bool,
        properties: Vec<Property>,
    }

    struct Enumeration {
        name: String,
        items: Vec<String>,
    }

    struct Deprecation {
        owner: String,
        name: String,
        replacement: String,
    }

    struct Environment {
        definitions: Vec<Definition>,
        has_enumerations: bool,
        enumerations: Vec<Enumeration>,
        has_capabilities: bool,
        classes: Vec<Class>,
        deprecations: Vec<Deprecation>,
        palette: Vec<String>,
    }

    struct Instance {
        name: String,
        class_name: String,
        has_parent: bool,
        parent: usize,
        module: Text,
    }

    struct Location {
        hierarchy: String,
        has_script: bool,
        script: usize,
    }

    /// Syntax or type error with its source span.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct Diagnostic {
        /// Affected source, possibly a dependency.
        module: String,

        /// Luau code for grouping equivalent diagnostics.
        code: i32,

        /// Zero-based start line.
        start_line: u32,

        /// Byte offset within the start line.
        start_column: u32,

        /// Zero-based line of the exclusive endpoint.
        end_line: u32,

        /// Exclusive byte offset within the end line.
        end_column: u32,

        /// Luau's explanation without location details.
        message: String,
    }

    /// Zero-based line and UTF-8 byte coordinates.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub struct Position {
        /// First line is zero.
        line: u32,

        /// Bytes from line start.
        column: u32,
    }

    /// Half-open span. Equal endpoints mark an insertion.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub struct Range {
        /// Inclusive start.
        start: Position,

        /// Exclusive end.
        end: Position,
    }

    /// Source span in a particular instance tree.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct SourceLocation {
        /// Host key shared by all instances.
        module: String,

        /// Instance-specific key for Luau queries.
        identity: String,

        /// Bytes to select in the source.
        range: Range,
    }

    /// Semantic token facts in the requested source.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub struct Highlight {
        /// Span of the reference.
        range: Range,

        /// Access to the binding.
        role: OccurrenceRole,

        /// Reference in the type namespace.
        is_type_namespace: bool,

        /// Reference to a builtin or environment declaration.
        is_builtin: bool,

        /// Highlight library globals as namespaces.
        is_library: bool,
    }

    /// Catalog and source lookup keys for editor help.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct Documentation {
        /// Symbol key in the active environment.
        symbol: String,

        /// Selected signature, empty for unresolved overloads.
        signature: String,

        /// Fallback declarations in lookup order.
        declarations: Vec<SourceLocation>,
    }

    struct NativeHover {
        location: SourceLocation,
        presentation: String,
        documentation: Documentation,
        is_namespace: bool,
        has_receiver: bool,
    }

    /// What accepting a suggestion inserts.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum CompletionKind {
        /// Field of a table or external type.
        Property,

        /// Value visible in scope.
        Binding,

        /// Keyword valid here, such as `then`.
        Keyword,

        /// String value, such as a service name.
        String,

        /// Type name visible in scope.
        Type,

        /// Module qualifier for exported names.
        Module,

        /// Anonymous function matching the expected signature.
        GeneratedFunction,

        /// Path component inside `require`.
        RequirePath,

        /// Directive following `--!`.
        HotComment,
    }

    /// Syntax surrounding the completion cursor.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum CompletionContext {
        /// Luau could not classify the position.
        Unknown,

        /// Value position, such as after `=`.
        Expression,

        /// Start of a new statement.
        Statement,

        /// Member access after `.` or `:`.
        Property,

        /// Type position, such as an annotation.
        Type,

        /// A keyword must continue the construct.
        Keyword,

        /// Inside a quoted value.
        String,

        /// Inside a `--!` directive.
        HotComment,
    }

    /// How a suggestion satisfies the expected type.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum Fit {
        /// Incompatible or no expected type.
        Mismatch,

        /// The value itself matches.
        Value,

        /// The call result matches.
        Result,
    }

    /// Binding locality for completion ranking.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum Origin {
        /// Declared in the current source.
        Module,

        /// Declared elsewhere or not a binding.
        External,
    }

    /// Cursor placement for callable suggestions.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum Parentheses {
        /// Insert the name alone.
        None,

        /// Append `()` and move past it.
        CursorAfter,

        /// Append `()` and select the argument position.
        CursorInside,
    }

    struct NativeCompletion {
        label: String,
        kind: CompletionKind,
        context: CompletionContext,
        is_function: bool,
        has_receiver: bool,
        presentations: Vec<String>,
        is_complete: bool,
        equivalence: usize,
        documentation: Documentation,
        insert_text: String,
        parentheses: Parentheses,
        replacement: Range,
        context_start: usize,
        should_replace_dot: bool,
        operation: Range,
        is_deprecated: bool,
        fit: Fit,
        origin: Origin,
    }

    struct NativeParameter {
        name: String,
        start: usize,
        end: usize,
        source_index: u32,
        is_variadic: bool,
    }

    struct NativeSignature {
        label: String,
        expanded: String,
        documentation: Documentation,
        parameters: Vec<NativeParameter>,
        active_parameter: u32,
        is_selected: bool,
    }

    /// How this occurrence uses the name.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum OccurrenceRole {
        /// Introduces the binding.
        Declaration,

        /// Uses the current value.
        Read,

        /// Replaces the value without reading it.
        Write,

        /// Updates the value, as in `x += 1`.
        ReadWrite,

        /// Refers to the type namespace.
        Type,
    }

    /// A use paired with its resolved declaration.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct Occurrence {
        /// Name at the use site.
        location: SourceLocation,

        /// Definition, possibly in another module.
        declaration: SourceLocation,

        /// Access at the use site.
        role: OccurrenceRole,

        /// Distinguishes types and values sharing a span.
        is_type_namespace: bool,
    }

    /// What the inlay describes.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum HintKind {
        /// Inferred local or parameter type.
        Type,

        /// Parameter name beside a call argument.
        Parameter,

        /// Inferred function return types.
        Return,
    }

    /// Key for fetching a hint's details later.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct HintSelector {
        /// Instance key from the original hint.
        identity: String,

        /// Insertion point in source bytes.
        position: Position,

        /// Disambiguates hints at one position.
        kind: HintKind,
    }

    struct NativeHint {
        location: SourceLocation,
        name: String,
        presentation: NativePresentation,
        kind: HintKind,
        is_obvious: bool,
        documentation: Documentation,
        has_parameter_index: bool,
        parameter_index: u32,
    }

    struct NativePresentation {
        compact: String,
        expanded: String,
        is_complete: bool,
        is_pack: bool,
    }

    /// `require` argument and its resolved destination.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct Import {
        /// Argument span to rewrite on rename.
        location: SourceLocation,

        /// Host key for the destination file.
        target: String,

        /// Destination in the importing instance's context.
        identity: String,

        /// Resolution followed the instance tree.
        is_instance: bool,
    }

    /// Callability known during export discovery.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum ExportKind {
        /// Can be called after import.
        Function,

        /// Known to be noncallable.
        Value,

        /// Requires type inference.
        Unresolved,
    }

    /// Readable property of a module's return value.
    #[derive(Clone, Debug)]
    pub struct Export {
        /// Field to select on the imported module.
        name: String,

        /// Callability at discovery time.
        kind: ExportKind,
    }

    /// Generic lists for forwarding an exported type.
    #[derive(Clone, Debug)]
    pub struct ExportType {
        /// Name after `Module.` in the alias.
        name: String,

        /// Declaration list with defaults and angle brackets.
        parameters: String,

        /// Argument list with angle brackets.
        arguments: String,
    }

    /// Exports common to every instance of a source.
    #[derive(Clone, Debug)]
    pub struct Exports {
        /// Shared return-value properties.
        members: Vec<Export>,

        /// Shared exported type aliases.
        types: Vec<ExportType>,

        /// Sources whose changes invalidate these exports.
        dependencies: Vec<String>,
    }

    struct Text {
        has_value: bool,
        value: String,
    }

    enum Status {
        Found,
        Missing,
        Ambiguous,
    }

    extern "Rust" {
        type Context<'host>;

        fn source(self: &Context<'_>, module: &str) -> Result<Text>;

        fn parent(self: &Context<'_>, module: &str, destination: &mut String) -> Result<Status>;

        fn child(
            self: &Context<'_>,
            module: &str,
            name: &str,
            destination: &mut String,
        ) -> Result<Status>;

        fn children(self: &Context<'_>, module: &str) -> Result<Vec<String>>;

        fn alias(
            self: &Context<'_>,
            module: &str,
            name: &str,
            destination: &mut String,
        ) -> Result<Status>;

        fn aliases(self: &Context<'_>, module: &str) -> Result<Vec<String>>;

        fn configuration(self: &Context<'_>, module: &str) -> Result<Configuration>;

        fn environment(self: &Context<'_>, name: &str) -> Result<Environment>;

        fn flags(self: &Context<'_>) -> Result<Vec<Flag>>;

        fn hierarchy(self: &Context<'_>, name: &str) -> Result<Vec<Instance>>;

        fn progress(self: &Context<'_>, module: &str, is_completed: bool) -> bool;

        fn advance(self: &Context<'_>, completed: usize, total: usize) -> bool;
    }

    unsafe extern "C++" {
        include!("native/frontend.hpp");
        include!("native/environment.hpp");
        include!("native/cancellation.hpp");
        include!("native/configuration.hpp");
        include!("native/flags.hpp");

        fn validate_flags(flags: &[Flag]) -> Result<()>;

        fn configure(
            previous: &[Language],
            name: &str,
            source: &str,
            is_executable: bool,
        ) -> Result<Language>;

        type Frontend<'host>;

        #[namespace = "Luau"]
        type FrontendCancellationToken;

        fn create<'host>(
            host: &'host Context<'host>,
            should_retain_types: bool,
        ) -> Result<UniquePtr<Frontend<'host>>>;

        fn check(self: Pin<&mut Frontend<'_>>, module: &str) -> Result<Vec<Diagnostic>>;

        fn queue(self: Pin<&mut Frontend<'_>>, module: &str) -> Result<()>;

        fn discover(self: Pin<&mut Frontend<'_>>, module: &str) -> Result<Exports>;

        fn exports(self: Pin<&mut Frontend<'_>>, module: &str) -> Result<Exports>;

        fn checks(self: &Frontend<'_>) -> usize;

        fn invalidate(self: Pin<&mut Frontend<'_>>, module: &str) -> Result<()>;

        fn refresh(self: Pin<&mut Frontend<'_>>) -> Result<()>;

        fn clear(self: Pin<&mut Frontend<'_>>) -> Result<()>;

        fn hover(
            self: Pin<&mut Frontend<'_>>,
            module: &str,
            line: u32,
            column: u32,
        ) -> Result<Vec<NativeHover>>;

        fn completion(
            self: Pin<&mut Frontend<'_>>,
            module: &str,
            line: u32,
            column: u32,
            should_defer: bool,
        ) -> Result<Vec<NativeCompletion>>;

        fn completion_detail(
            self: Pin<&mut Frontend<'_>>,
            module: &str,
            line: u32,
            column: u32,
            index: usize,
        ) -> Result<Vec<NativeCompletion>>;

        fn signatures(
            self: Pin<&mut Frontend<'_>>,
            module: &str,
            line: u32,
            column: u32,
        ) -> Result<Vec<NativeSignature>>;

        fn definitions(
            self: Pin<&mut Frontend<'_>>,
            module: &str,
            line: u32,
            column: u32,
            should_resolve_types: bool,
        ) -> Result<Vec<SourceLocation>>;

        fn occurrences(
            self: Pin<&mut Frontend<'_>>,
            module: &str,
            line: u32,
            column: u32,
            include_related: bool,
        ) -> Result<Vec<Occurrence>>;

        fn callers(
            self: Pin<&mut Frontend<'_>>,
            candidates: &[String],
            module: &str,
            line: u32,
            column: u32,
        ) -> Result<Vec<SourceLocation>>;

        fn references(
            self: Pin<&mut Frontend<'_>>,
            candidates: &[String],
            declarations: &[Occurrence],
        ) -> Result<Vec<Occurrence>>;

        fn highlights(self: Pin<&mut Frontend<'_>>, module: &str) -> Result<Vec<Highlight>>;

        fn rename(
            self: Pin<&mut Frontend<'_>>,
            module: &str,
            line: u32,
            column: u32,
            name: &str,
            candidates: &[String],
        ) -> Result<Vec<Occurrence>>;

        fn hints_range(
            self: Pin<&mut Frontend<'_>>,
            module: &str,
            start: Position,
            end: Position,
            is_expanded: bool,
        ) -> Result<Vec<NativeHint>>;

        fn hint_subjects(
            self: Pin<&mut Frontend<'_>>,
            selectors: &[HintSelector],
        ) -> Result<Vec<NativeHint>>;

        fn imports(self: Pin<&mut Frontend<'_>>, module: &str) -> Result<Vec<Import>>;

        fn require_path(self: Pin<&mut Frontend<'_>>, module: &str, target: &str)
        -> Result<String>;

        fn cancellation(self: &Frontend<'_>) -> SharedPtr<FrontendCancellationToken>;

        fn builtins(configuration: &BuiltinFlags<'_>, symbols: &mut Vec<Builtin>) -> Result<bool>;

        fn cancel(token: &SharedPtr<FrontendCancellationToken>);
        fn reset(token: &SharedPtr<FrontendCancellationToken>);
    }
}

use std::collections::BTreeMap;

use crate::{
    configuration::{Configuration, Mode},
    environment::Environment,
    flags::Flag,
    host::Context,
    instances::Instance,
};

unsafe impl Send for bindings::FrontendCancellationToken {}
unsafe impl Sync for bindings::FrontendCancellationToken {}

impl From<Configuration> for bindings::Configuration {
    fn from(configuration: Configuration) -> Self {
        let Configuration {
            mode,
            globals,
            environment,
            flags: overrides,
            locations,
            should_report_type_errors,
        } = configuration;

        let mode = match mode {
            Mode::NoCheck => bindings::Mode::NoCheck,
            Mode::NonStrict => bindings::Mode::NonStrict,
            Mode::Strict => bindings::Mode::Strict,
        };

        Self {
            mode,
            globals,
            environment: environment.into(),
            flags: flags(overrides),
            locations: locations
                .into_iter()
                .map(|location| bindings::Location {
                    hierarchy: location.hierarchy,
                    has_script: location.script.is_some(),
                    script: location.script.unwrap_or_default(),
                })
                .collect(),
            should_report_type_errors,
        }
    }
}

impl From<Environment> for bindings::Environment {
    fn from(environment: Environment) -> Self {
        Self {
            definitions: environment
                .definitions
                .into_iter()
                .map(|definition| bindings::Definition {
                    name: definition.name,
                    namespace: definition.namespace,
                    source: definition.source.to_string(),
                })
                .collect(),
            has_enumerations: environment.enumerations.is_some(),
            enumerations: environment
                .enumerations
                .as_deref()
                .into_iter()
                .flat_map(BTreeMap::iter)
                .map(|(name, items)| bindings::Enumeration {
                    name: name.clone(),
                    items: items.clone(),
                })
                .collect(),
            has_capabilities: environment.classes.is_some(),
            classes: environment
                .classes
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|class| bindings::Class {
                    name: class.name.clone(),
                    is_service: class.is_service,
                    is_creatable: class.is_creatable,
                    properties: class
                        .properties
                        .iter()
                        .map(|property| bindings::Property {
                            name: property.name.clone(),
                            can_read: property.can_read,
                            can_write: property.can_write,
                        })
                        .collect(),
                })
                .collect(),
            deprecations: environment
                .deprecations
                .iter()
                .map(|deprecation| bindings::Deprecation {
                    owner: deprecation.owner.clone(),
                    name: deprecation.name.clone(),
                    replacement: deprecation.replacement.clone().unwrap_or_default(),
                })
                .collect(),
            palette: environment.palette.to_vec(),
        }
    }
}

impl From<Instance> for bindings::Instance {
    fn from(instance: Instance) -> Self {
        Self {
            name: instance.name,
            class_name: instance.class,
            has_parent: instance.parent.is_some(),
            parent: instance.parent.unwrap_or_default(),
            module: instance.module.into(),
        }
    }
}

impl From<Option<String>> for bindings::Text {
    fn from(value: Option<String>) -> Self {
        Self {
            has_value: value.is_some(),
            value: value.unwrap_or_default(),
        }
    }
}

pub(crate) fn flags(values: BTreeMap<String, Flag>) -> Vec<bindings::Flag> {
    values
        .into_iter()
        .map(|(name, value)| match value {
            Flag::Boolean(is_enabled) => bindings::Flag {
                name,
                kind: bindings::FlagKind::Boolean,
                is_enabled,
                integer: 0,
            },

            Flag::Integer(integer) => bindings::Flag {
                name,
                kind: bindings::FlagKind::Integer,
                is_enabled: false,
                integer,
            },
        })
        .collect()
}
