use std/assert

const SOURCES = {
    highlights.scm: queries/neovim/highlights.scm
    indents.scm: queries/indents.scm
    injections.scm: queries/injections.scm
    textobjects.scm: queries/textobjects.scm
}

const CAPTURES = [
    [upstream, zed];
    [variable.member, property]
    [variable.builtin, variable.special]
    [module.builtin, variable.special]
    [module, "variable @module"]
    [comment.documentation, comment.doc]
    [string.regexp, string.regex]
]

def main []: nothing -> string {
    help main
}

def "main sync" []: nothing -> nothing {
    for query in (fetch | queries) {
        $query.source | save --force $query.path
    }

    print "Synced Zed queries"
}

def "main check" []: nothing -> nothing {
    let checkout = fetch

    for query in ($checkout | queries) {
        assert ((open --raw $query.path) == $query.source) $"($query.path) is stale. Run `nu scripts/queries.nu sync`."
    }

    tree-sitter build --output editors/zed/grammars/luau.so $checkout

    cd editors/zed
    ts_query_ls check --format languages
}

def fetch []: nothing -> string {
    let grammar = open editors/zed/extension.toml | get grammars.luau
    let checkout = "editors/zed/grammars/luau"

    if not ($checkout | path exists) {
        git init --quiet $checkout
    }

    git -C $checkout fetch --quiet --depth 1 $grammar.repository $grammar.rev
    git -C $checkout checkout --quiet --detach FETCH_HEAD

    $checkout
}

def queries []: string -> list<record<path: string, source: string>> {
    let checkout = $in

    $SOURCES | items {|name, upstream|
        let source = open --raw ($checkout | path join $upstream)
        | str replace --all --regex '(?m)^; @(generated|end generated) .*\n' ''

        {
            path: $"editors/zed/languages/luau/($name)"
            source: ($CAPTURES | reduce --fold $source {|capture, text|
                let pattern = $"@($capture.upstream | str replace --all . \.)" + '([\s)])'
                $text | str replace --all --regex $pattern $"@($capture.zed)$1"
            })
        }
    }
}
