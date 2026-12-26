/// Rules that a preset selects together.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Group {
    /// Likely mistakes.
    Default,

    /// Matters of taste.
    Optional,
}

macro_rules! catalog {
    ($(
        #[doc = $description:literal]
        $rule:ident $name:literal $group:ident [$($luau:literal),*],
    )*) => {
        /// Check that can be turned on and off.
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum Rule {
            $(
                #[doc = $description]
                $rule,
            )*
        }

        impl Rule {
            /// Every rule in documentation order.
            pub const ALL: &'static [Self] = &[$(Self::$rule,)*];

            /// Returns the name used in settings and comments.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$rule => $name,)*
                }
            }

            /// Returns what the rule reports.
            #[must_use]
            pub const fn description(self) -> &'static str {
                match self {
                    $(Self::$rule => $description.trim_ascii(),)*
                }
            }

            /// Returns the group that the rule belongs to.
            #[must_use]
            pub const fn group(self) -> Group {
                match self {
                    $(Self::$rule => Group::$group,)*
                }
            }

            const fn renamed(self) -> &'static str {
                match self {
                    $(Self::$rule => concat!("This rule is called `", $name, "`."),)*
                }
            }

            /// Returns the names of Luau's own rules that this one covers.
            #[must_use]
            pub const fn luau(self) -> &'static [&'static str] {
                match self {
                    $(Self::$rule => &[$($luau),*],)*
                }
            }
        }
    };
}

catalog! {
    /// Unknown string escapes.
    BadStringEscape "bad_string_escape" Default [],

    /// `==` or `~=` with NaN, even against itself.
    CompareNan "compare_nan" Default [],

    /// Conditions that always succeed or always fail, except in endless loops.
    ConstantCondition "constant_condition" Default [],

    /// `t == {}` tests identity, not emptiness.
    ConstantTableComparison "constant_table_comparison" Default [],

    /// `#t` as a condition; zero is truthy.
    LengthAsCondition "length_as_condition" Default [],

    /// Numeric `for` with a zero step.
    ZeroStepLoop "zero_step_loop" Default [],

    /// Division or modulo by literal zero.
    DivideByZero "divide_by_zero" Default [],

    /// Empty conditional branches.
    EmptyIf "empty_if" Default [],

    /// Empty loop bodies.
    EmptyLoop "empty_loop" Default [],

    /// Identical branch bodies.
    IfSameThenElse "if_same_then_else" Default [],

    /// Mixed list entries and keyed fields.
    MixedTable "mixed_table" Optional [],

    /// `a = b; b = a` instead of a swap.
    AlmostSwapped "almost_swapped" Default [],

    /// Discarded results of pure calls like `math.floor`.
    MustUse "must_use" Default [],

    /// Redundant assignments like `x = x`.
    SelfAssignment "self_assignment" Default [],

    /// Unchecked `pcall` or `xpcall` success flags.
    IgnoredPcallResult "ignored_pcall_result" Default [],

    /// Assignments to undeclared globals.
    UnscopedVariables "unscoped_variables" Default [],

    /// `Color3.new` components outside 0–1.
    RobloxIncorrectColor3NewBounds "roblox_incorrect_color3_new_bounds" Default [],

    /// Zero offsets (`fromScale`) or zero scales (`fromOffset`).
    RobloxManualFromscaleOrFromoffset "roblox_manual_fromscale_or_fromoffset" Default [],

    /// `Players:GetChildren()` can include non-players.
    RobloxPreferGetPlayers "roblox_prefer_get_players" Default [],

    /// Two numbers set X scale and offset, not X and Y.
    RobloxSuspiciousUdim2New "roblox_suspicious_udim2_new" Default [],

    /// Bindings and imports that are never read.
    UnusedVariable "unused_variable" Default ["LocalUnused", "FunctionUnused", "ImportUnused"],

    /// Access to globals listed in `names`.
    RestrictedGlobals "restricted_globals" Default [],

    /// String imports listed in `paths`.
    RestrictedModulePaths "restricted_module_paths" Default [],

    /// Reads of globals that nothing defines, in files without type checking.
    UnknownGlobal "unknown_global" Default ["UnknownGlobal"],

    /// Globals confined to one function.
    GlobalUsedAsLocal "global_used_as_local" Default ["GlobalUsedAsLocal"],

    /// Names hiding locals or referenced globals.
    LocalShadow "local_shadow" Default ["LocalShadow"],

    /// Consecutive statements starting on one line.
    SameLineStatement "same_line_statement" Default ["SameLineStatement"],

    /// Continuations not indented past the statement start.
    MultiLineStatement "multi_line_statement" Default ["MultiLineStatement"],

    /// Writes to declared globals.
    BuiltinGlobalWrite "builtin_global_write" Default ["BuiltinGlobalWrite"],

    /// Reads of the `_` placeholder.
    PlaceholderRead "placeholder_read" Default ["PlaceholderRead"],

    /// Statements after `return`, `break`, `continue`, or `error`.
    UnreachableCode "unreachable_code" Default ["UnreachableCode"],

    /// Unknown names compared with `type` or `typeof`.
    UnknownType "unknown_type" Default ["UnknownType"],

    /// Suspicious loop bounds, direction, or indexing.
    ForRange "for_range" Default ["ForRange"],

    /// Mismatched value and binding counts.
    UnbalancedAssignment "unbalanced_assignment" Default ["UnbalancedAssignment"],

    /// Mixed explicit and implicit returns outside strict mode.
    ImplicitReturn "implicit_return" Default ["ImplicitReturn"],

    /// Duplicate table keys or indices.
    TableLiteral "table_literal" Default ["TableLiteral"],

    /// Locals read but never assigned.
    UninitializedLocal "uninitialized_local" Default ["UninitializedLocal"],

    /// Duplicate function definitions in one block.
    DuplicateFunction "duplicate_function" Default ["DuplicateFunction"],

    /// Repeated conditions in `if`, `and`, or `or` chains.
    DuplicateCondition "duplicate_condition" Default ["DuplicateCondition"],

    /// Names repeated in one declaration.
    DuplicateLocal "duplicate_local" Default ["DuplicateLocal"],

    /// `a and b or c` with `b` equal to `nil` or `false`.
    MisleadingAndOr "misleading_and_or" Default ["MisleadingAndOr"],

    /// Numeric literals outside representable precision or range.
    IntegerParsing "integer_parsing" Default ["IntegerParsing"],

    /// `not a == b` and other misleading comparisons.
    ComparisonPrecedence "comparison_precedence" Default ["ComparisonPrecedence"],

    /// Invalid, repeated, or misplaced `--!` directives.
    CommentDirective "comment_directive" Default ["CommentDirective"],

    /// `@native` in a `--!native` module.
    RedundantNativeAttribute "redundant_native_attribute" Default ["RedundantNativeAttribute"],

    /// Invalid format, pack, pattern, replacement, or date strings.
    FormatString "format_string" Default ["FormatString"],

    /// Off-by-one positions or a shared table in `table.create`.
    TableOperations "table_operations" Default ["TableOperations"],

    /// Deprecated table APIs, numeric `getfenv`/`setfenv`, or `@deprecated` calls.
    DeprecatedApi "deprecated_api" Default ["DeprecatedApi", "DeprecatedGlobal"],

    /// `require` without one known path or instance.
    NonConstRequire "non_const_require" Optional [],

    /// `type(x == 'number')` instead of `type(x) == 'number'`.
    TypeCheckInsideCall "type_check_inside_call" Optional [],

    /// Locals never reassigned, even if their contents change.
    PreferConst "prefer_const" Optional [],

    /// `and`/`or` in place of an `if` expression.
    AndOrConditional "and_or_conditional" Optional [],

    /// Nested branches that can share one condition.
    CollapsibleIf "collapsible_if" Optional [],

    /// `else` after all earlier branches return.
    ElseAfterReturn "else_after_return" Optional [],

    /// Negated conditions with swappable branches.
    NegatedCondition "negated_condition" Optional [],

    /// Unnecessary parentheses around conditions.
    ParenthesizedConditions "parenthesized_conditions" Optional [],

    /// Branches assigning the same local.
    IfExpressionAssignment "if_expression_assignment" Optional [],

    /// All global reads and writes.
    GlobalUsage "global_usage" Optional [],

    /// Repeated math calls with fixed inputs, like `math.sqrt(2)`.
    LoopInvariantCall "loop_invariant_call" Optional [],

    /// Entry-copying loops replaceable by `table.clone`.
    ManualTableClone "manual_table_clone" Optional [],

    /// Repeated copying of a growing string.
    StringConcatInLoop "string_concat_in_loop" Optional [],
}

impl Rule {
    /// Finds the rule that includes one of Luau's own warnings.
    #[must_use]
    pub fn from_luau(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|rule| rule.luau().contains(&name))
    }

    /// Returns whether some of the rule's findings depend on types, which only [`typed`] has.
    ///
    /// [`typed`]: crate::typed
    #[must_use]
    pub const fn needs_types(self) -> bool {
        matches!(
            self,
            Self::DeprecatedApi | Self::FormatString | Self::TableOperations
        )
    }

    /// Finds a rule by its exact name.
    ///
    /// # Errors
    /// No rule has this name, or only Luau calls it that.
    pub fn named(name: &str) -> Result<Self, &'static str> {
        if let Some(rule) = Self::ALL.iter().find(|rule| rule.name() == name) {
            return Ok(*rule);
        }

        Err(Self::from_luau(name).map_or("There is no lint rule with this name.", Self::renamed))
    }
}
