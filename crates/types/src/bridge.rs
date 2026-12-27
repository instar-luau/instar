#[cxx::bridge(namespace = "instar")]
pub(crate) mod native {
    enum Mode {
        NoCheck,
        NonStrict,
        Strict,
    }

    struct Setting<'text> {
        name: &'text str,
        is_boolean: bool,
        value: i32,
    }

    /// What scripts may do with a property of a Roblox class.
    #[derive(Clone, Debug, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub struct Property {
        /// Name of the property.
        pub name: String,

        /// Whether scripts may read it.
        #[serde(rename = "read")]
        pub can_read: bool,

        /// Whether scripts may change it.
        #[serde(rename = "write")]
        pub can_write: bool,
    }

    /// What scripts may do with a Roblox class.
    #[derive(Clone, Debug, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub struct Class {
        /// Name of the class.
        pub name: String,

        /// Whether `game:GetService` provides it.
        #[serde(rename = "service")]
        pub is_service: bool,

        /// Whether `Instance.new` creates it.
        #[serde(rename = "creatable")]
        pub is_creatable: bool,

        /// Properties with other permissions than their declarations say.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub properties: Vec<Property>,
    }

    /// Members of `Enum`.
    #[derive(Clone, Debug, Deserialize, Serialize)]
    pub struct Enumeration {
        /// Name after `Enum.`.
        pub name: String,

        /// Names of the items.
        pub items: Vec<String>,
    }

    /// Class member that scripts should no longer use.
    #[derive(Clone, Debug, Deserialize, Serialize)]
    pub struct Deprecation {
        /// Class with the member.
        pub owner: String,

        /// Name of the member.
        pub member: String,

        /// What to use instead, or an empty text.
        pub replacement: String,
    }

    /// Class, or member of one, that only works on one side of a running game.
    #[derive(Clone, Debug, Deserialize, Serialize)]
    pub struct Restriction {
        /// Class that it applies to.
        pub owner: String,

        /// Name of the member, or an empty text for the whole class.
        pub member: String,

        /// Whether it works on clients instead of the server.
        #[serde(rename = "client")]
        pub is_client: bool,
    }

    /// Side of a running game that a module runs on.
    enum Runtime {
        Shared,
        Client,
        Server,
    }

    /// Value or type that Luau itself declares.
    #[derive(Clone, Debug)]
    pub struct Builtin {
        /// Name with its owner, such as `math.floor`.
        pub name: String,

        /// Symbol that documents it, or an empty text.
        pub documentation: String,

        /// Whether it is a type instead of a value.
        pub is_type: bool,

        /// Whether it belongs to another value or type.
        pub is_member: bool,

        /// Whether only type functions can use it.
        pub is_type_function: bool,
    }

    struct Library<'text> {
        package: &'text str,
        path: &'text str,
        text: &'text str,
    }

    struct Environment<'text> {
        name: &'text str,
        is_roblox: bool,
        roblox: &'text str,
        enumerations: &'text [Enumeration],
        classes: &'text [Class],
        deprecations: &'text [Deprecation],
        restrictions: &'text [Restriction],
        palette: &'text [String],
        declarations: Vec<Library<'text>>,
    }

    struct Instance<'text> {
        name: &'text str,
        class_name: &'text str,
        parent: usize,
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    struct Import {
        argument: usize,
        module: String,

        /// Whether the module does not exist where the importing one runs.
        is_absent: bool,
    }

    struct Module<'text> {
        name: &'text str,
        path: &'text str,

        /// How messages call the module.
        label: &'text str,

        environment: &'text str,

        /// Instances around the module, or nothing if it is only a file.
        tree: SharedPtr<Tree>,

        instance: usize,
        is_script: bool,
        runtime: Runtime,
        mode: Mode,
        has_type_errors: bool,
        globals: &'text [String],

        /// Names of the Luau warnings to report.
        lints: &'text [String],

        imports: &'text [Import],
    }

    struct Report {
        path: String,
        start_line: u32,
        start_column: u32,
        end_line: u32,
        end_column: u32,
        code: i32,

        /// Name of the Luau warning, or an empty text for errors.
        lint: String,

        message: String,
    }

    struct Point {
        line: u32,
        column: u32,
    }

    struct Declaration {
        module: String,
        start: Point,
        end: Point,
    }

    struct Description {
        is_found: bool,
        start: Point,
        end: Point,
        text: String,
        signature: String,
        owner: String,
        documentation: String,
        declaration: Declaration,
        arguments: Vec<String>,
        is_function: bool,
        is_method: bool,
        is_namespace: bool,
    }

    /// Position in a module, whose code may be newer than the last check.
    struct Place<'text> {
        module: &'text str,
        line: u32,
        column: u32,
        changed: Point,
        text: &'text str,
        imports: &'text [Import],
    }

    /// What a suggestion stands for.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum SuggestionKind {
        /// Member of a value.
        Property,

        /// Variable, parameter, or global.
        Binding,

        /// Keyword of the language.
        Keyword,

        /// Type.
        Type,

        /// Module that qualifies types.
        Module,

        /// Function that the code around it asks for.
        Generated,

        /// Comment such as `--!strict`.
        Directive,

        /// Contents of a string.
        Text,
    }

    /// Whether to write parentheses after a suggestion.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum Parentheses {
        /// It is not called.
        None,

        /// The call has no arguments.
        After,

        /// The call has arguments.
        Inside,
    }

    /// How well a suggestion suits the type that the code around it asks for.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum Fit {
        /// It has another type, or any type will do.
        None,

        /// It has that type.
        Value,

        /// Calling it returns that type.
        Result,
    }

    /// Kind of code at a position.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum Context {
        /// Nothing recognizable.
        Unknown,

        /// Value.
        Expression,

        /// Start of a statement.
        Statement,

        /// Member of a value.
        Property,

        /// Type annotation.
        Type,

        /// Only a keyword.
        Keyword,

        /// Contents of a string.
        Text,

        /// Comment such as `--!strict`.
        Directive,
    }

    /// Code that may continue a file.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct Suggestion {
        /// What to show and look for.
        pub label: String,

        /// What it stands for.
        pub kind: SuggestionKind,

        /// Code to insert, or an empty text for the label.
        pub insertion: String,

        /// Whether to write parentheses after it.
        pub parentheses: Parentheses,

        /// Names of the arguments that a call needs, or nothing if any of them has no name.
        pub parameters: Vec<String>,

        /// How well it suits the code around it.
        pub fit: Fit,

        /// Whether it can be called.
        pub is_function: bool,

        /// Whether it is called with a colon.
        pub is_method: bool,

        /// Whether code should no longer use it.
        pub is_deprecated: bool,

        /// Whether the dot before it has to become a colon.
        pub needs_colon: bool,
    }

    /// What may continue a file at a position.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct Suggestions {
        /// Kind of code at the position.
        pub context: Context,

        /// Every candidate, sorted by label.
        pub entries: Vec<Suggestion>,
    }

    /// Parameter of a function type.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct Parameter {
        /// Name, `...`, or an empty text if it has none.
        pub name: String,

        /// Its type.
        pub text: String,
    }

    struct Field {
        name: String,
        is_function: bool,
    }

    struct Signature {
        start: Point,
        documentation: String,
        key: String,
        is_chosen: bool,
        is_single: bool,
        returns: String,
        declaration: Declaration,
        generics: Vec<String>,
        parameters: Vec<Parameter>,
    }

    /// What an inferred fact beside code is about.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum HintKind {
        /// Type of a variable or parameter.
        Type,

        /// Type that a function returns.
        Return,

        /// Parameter that an argument is for.
        Parameter,
    }

    /// What to look for at a position.
    #[derive(Debug)]
    pub enum Aspect {
        /// Declaration of the member that the code names.
        Member,

        /// Declaration of the function, table, or class that the code stands for.
        Type,
    }

    struct Hint {
        kind: HintKind,
        position: Point,
        name: String,
        text: String,
    }

    unsafe extern "C++" {
        include!("native/builtins.hpp");
        include!("native/evaluation.hpp");
        include!("native/flags.hpp");
        include!("native/program.hpp");

        type Monitor;
        type Program;
        type Queue;
        type Source;
        type Tree;
        type View;

        fn builtins() -> Result<Vec<Builtin>>;
        fn set_flags(settings: &[Setting<'_>]) -> Result<()>;
        fn evaluate(source: &str) -> Result<String>;
        fn parse(text: &str, is_definition: bool) -> Result<SharedPtr<Source>>;

        fn monitor() -> SharedPtr<Monitor>;
        fn cancel(self: &Monitor);
        fn is_cancelled(self: &Monitor) -> bool;
        fn completed(self: &Monitor) -> usize;
        fn total(self: &Monitor) -> usize;

        fn queue() -> UniquePtr<Queue>;
        fn work(self: &Queue);
        fn close(self: &Queue);

        fn program(retains_types: bool) -> Result<UniquePtr<Program>>;

        fn declare(self: Pin<&mut Program>, environment: &Environment<'_>) -> Result<Vec<Report>>;

        fn plant(
            self: &Program,
            environment: &str,
            instances: &[Instance<'_>],
        ) -> Result<SharedPtr<Tree>>;

        fn insert(
            self: Pin<&mut Program>,
            module: &Module<'_>,
            source: &SharedPtr<Source>,
        ) -> Result<()>;

        fn remove(self: Pin<&mut Program>, name: &str);

        fn check(
            self: Pin<&mut Program>,
            names: &[String],
            queue: &Queue,
            monitor: &Monitor,
        ) -> Result<()>;

        fn is_outdated(self: &Program, name: &str) -> bool;
        fn reports(self: Pin<&mut Program>, names: &[String]) -> Result<Vec<Report>>;
        fn view(self: &Program) -> Result<SharedPtr<View>>;

        fn describe(
            self: &View,
            place: &Place<'_>,
            source: &SharedPtr<Source>,
        ) -> Result<Description>;

        fn suggest(
            self: &View,
            place: &Place<'_>,
            source: &SharedPtr<Source>,
        ) -> Result<Suggestions>;

        fn detail(
            self: &View,
            place: &Place<'_>,
            source: &SharedPtr<Source>,
            label: &str,
        ) -> Result<Description>;

        fn signatures(
            self: &View,
            place: &Place<'_>,
            source: &SharedPtr<Source>,
        ) -> Result<Vec<Signature>>;

        fn hints(self: &View, module: &str) -> Result<Vec<Hint>>;
        fn fields(self: &View, module: &str) -> Result<Vec<Field>>;

        fn origins(
            self: &View,
            module: &str,
            points: &[Point],
            aspect: Aspect,
            member: &str,
        ) -> Result<Vec<Declaration>>;
    }
}

// SAFETY: Its members are atomic.
unsafe impl Send for native::Monitor {}

// SAFETY: Its members are atomic.
unsafe impl Sync for native::Monitor {}

// SAFETY: Its members are only used with its mutex locked.
unsafe impl Sync for native::Queue {}

// SAFETY: Nothing in it belongs to the thread that made it.
unsafe impl Send for native::Program {}

// SAFETY: Nothing in it belongs to the thread that made it.
unsafe impl Send for native::Source {}

// SAFETY: It does not change after it is made, and `shared_ptr` counts atomically.
unsafe impl Sync for native::Source {}

// SAFETY: Nothing in it belongs to the thread that made it.
unsafe impl Send for native::Tree {}

// SAFETY: It only adds types with its mutex locked, and `shared_ptr` counts atomically.
unsafe impl Sync for native::Tree {}

// SAFETY: Nothing in it belongs to the thread that made it.
unsafe impl Send for native::View {}

// SAFETY: It answers one question at a time with a mutex locked, and only shares types that a check does not change.
unsafe impl Sync for native::View {}
