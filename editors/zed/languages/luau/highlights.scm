(identifier) @variable

[(line_comment) (block_comment)] @comment
[(quoted_string) (long_string) (interpolation_content)] @string
[(unicode_escape) (decimal_escape) (hex_escape) (whitespace_escape) (simple_escape)] @string.escape
(number) @number
[(boolean) (boolean_type)] @boolean
[(nil) (nil_type)] @constant.builtin
(vararg_expression) @constant

[
  (access_qualifier)
  (break_statement)
  (continue_statement)
  "class"
  "const"
  "declare"
  "do"
  "else"
  "elseif"
  "end"
  "export"
  "extends"
  "extern"
  "for"
  "function"
  "if"
  "in"
  "local"
  "open"
  "private"
  "public"
  "repeat"
  "return"
  "then"
  "type"
  "until"
  "while"
  "with"
] @keyword

(typeof_type "typeof" @keyword)

[
  "and" "or" "not"
  "+" "-" "*" "/" "//" "%" "^" "#"
  "==" "~=" "<" "<=" ">" ">=" ".." "="
  "+=" "-=" "*=" "/=" "//=" "%=" "^=" "..="
  "::" "->" "|" "&" "?"
] @operator

["," ";" "." ":"] @punctuation.delimiter
["(" ")" "[" "]" "{" "}" "<<" ">>"] @punctuation.bracket
(interpolated_string ["`" "{" "}"] @punctuation.special)

(attribute name: (identifier) @attribute)
(parameterized_attribute name: (identifier) @attribute)
(parameter name: (identifier) @variable.parameter)
(declare_parameter name: (identifier) @variable.parameter)
(function_type_parameter name: (identifier) @variable.parameter)
(const_declaration bindings: (binding_list (binding name: (identifier) @constant)))

(function_name name: (identifier) @function)
(function_name field: (identifier) @function)
(function_name method: (identifier) @function)
(local_function_declaration name: (identifier) @function)
(const_function_declaration name: (identifier) @function)
(declare_function name: (identifier) @function)
(extern_method name: (identifier) @function)
(class_method name: (identifier) @function)
(method_call_expression method: (identifier) @function)
(type_instantiation_expression function: (identifier) @function)

(field_expression field: (identifier) @property)
(table_field key: (identifier) @property)
(property_type name: (identifier) @property)
(extern_property name: (identifier) @property)
(class_property name: (identifier) @property)
(call_expression
  function: [(identifier) @function (field_expression field: (identifier) @function)])
(type_instantiation_expression function: (field_expression field: (identifier) @function))

(type_function_declaration name: (identifier) @type)
(type_alias_declaration name: (identifier) @type)
(extern_type_declaration name: (identifier) @type)
(extern_type_declaration supertype: (identifier) @type)
(class_declaration name: (identifier) @type)
(class_reference name: (identifier) @type)
(type_reference name: (identifier) @type)
(generic_type_definition name: (identifier) @type)
(generic_type_pack_definition name: (identifier) @type)
(generic_type name: (identifier) @type)
(generic_type_pack name: (identifier) @type)

((type_reference name: (identifier) @type.builtin)
  (#any-of? @type.builtin
    "any" "boolean" "buffer" "never" "nil" "number" "string" "thread" "unknown" "userdata" "vector"))
