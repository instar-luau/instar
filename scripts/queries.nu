def main []: nothing -> nothing {
    cd editors/zed

    let grammar = open extension.toml | get grammars.luau

    if not ("grammars/luau" | path exists) {
        git init --quiet grammars/luau
    }

    git -C grammars/luau fetch --quiet --depth 1 $grammar.repository $grammar.rev
    git -C grammars/luau checkout --quiet --detach FETCH_HEAD

    tree-sitter build --output grammars/luau.so grammars/luau

    ts_query_ls check --format languages
}
