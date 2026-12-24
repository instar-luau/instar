def main []: nothing -> string {
    help main
}

def "main plan" []: nothing -> string {
    let configuration = open dist-workspace.toml | get dist
    let version = dist --version | str trim | split row --regex \s+ | last

    if $version != $configuration.cargo-dist-version {
        error make {
            msg: $"Expected dist ($configuration.cargo-dist-version), found ($version)."
            labels: [
                {
                    text: "installed version"
                    span: (metadata $version).span
                }
            ]
        }
    }

    let matrix = {
        include: ($configuration.targets | each {|target|
            let runner = match $target {
                aarch64-apple-darwin | x86_64-apple-darwin => "macos-26"
                aarch64-unknown-linux-gnu => "ubuntu-26.04-arm"
                x86_64-unknown-linux-gnu => "ubuntu-26.04"
                aarch64-pc-windows-msvc | x86_64-pc-windows-msvc => "windows-2025"

                _ => {
                    error make {
                        msg: $"No build runner for ($target).", 
                        labels: [
                            {
                                text: "unsupported target"
                                span: (metadata $target).span
                            }
                        ]
                    }
                }
            }

            {target: $target, runner: $runner}
        })
    }

    $"matrix=($matrix | to json --raw)\n" | save --append $env.GITHUB_OUTPUT

    dist plan ...(tag) --output-format json
}

def tag []: nothing -> list<string> {
    if $env.GITHUB_REF_TYPE == tag {
        [--tag $env.GITHUB_REF_NAME]
    } else {
        []
    }
}

def "main archive" []: nothing -> nothing {
    rustup target add $env.TARGET
    let manifest = dist build --artifacts local --target $env.TARGET ...(tag) --output-format json | from json

    if ($env.TARGET | str ends-with linux-gnu) {
        verify $"target/($env.TARGET)/dist/instar"
    }

    let destination = $"target/distrib/($env.TARGET)-dist-manifest.json"
    $manifest | save --force $destination
    let paths = $manifest.upload_files | append $destination | str join (char newline)
    $"paths<<EOF\n($paths)\nEOF\n" | save --append $env.GITHUB_OUTPUT
}

def verify [executable: path]: nothing -> nothing {
    let supported = open dist-workspace.toml | get dist.min-glibc-version.*

    let required = objdump --dynamic-syms $executable
    | parse --regex 'GLIBC_(?<major>\d+)\.(?<minor>\d+)'
    | into int major minor
    | sort-by major minor
    | last
    | $"($in.major).($in.minor)"

    if ([$supported $required] | sort --natural | last) != $supported {
        error make {
            msg: $"($executable) needs glibc ($required), but the installer accepts ($supported)."
        }
    }
}

def "main package" []: nothing -> nothing {
    dist build --artifacts global ...(tag)
    let manifest = dist manifest --artifacts all ...(tag) --output-format json | from json

    let archives = glob --no-dir 'target/distrib/instar-cli-*.tar.xz'

    if ($archives | is-empty) {
        error make {msg: "Expected instar-cli-*.tar.xz in target/distrib."}
    }

    mut compatible = []

    for archive in $archives {
        let destination = $archive | str replace --regex \.xz$ .gz
        let checksum = $"($destination).sha256"
        xz --decompress --stdout -- $archive | gzip --no-name | save --raw --force $destination
        let digest = open --raw $destination | hash sha256
        let filename = $destination | path basename
        $"($digest)  ($filename)\n" | save --force $checksum
        $compatible ++= [$destination $checksum]
    }

    let manifest = $manifest | update upload_files ($manifest.upload_files | append $compatible)
    $manifest | save --force dist-manifest.json
}

def "main publish" []: nothing -> string {
    let manifest = open dist-manifest.json
    let notes = $env.RUNNER_TEMP | path join notes.md
    $manifest.announcement_changelog | save --force $notes

    let packages = glob --no-dir 'target/packages/*.vsix'

    if ($packages | is-empty) {
        error make {msg: "No packages matching target/packages/*.vsix."}
    }

    let arguments = if $manifest.announcement_is_prerelease {
        [--prerelease]
    } else {
        []
    }

    let tag = $env.GITHUB_REF_NAME
    let existing = gh release view $tag --json url,assets,isDraft,isPrerelease | complete

    let release = if $existing.exit_code == 0 {
        let published = $existing.stdout | from json

        if $published.isDraft or $published.isPrerelease != $manifest.announcement_is_prerelease {
            error make {
                msg: $"Release ($tag): expected draft=false, prerelease=($manifest.announcement_is_prerelease); found draft=($published.isDraft), prerelease=($published.isPrerelease)."
            }
        }

        let assets = $published.assets | get name
        let missing = $manifest.upload_files | append $packages | where ($it | path basename) not-in $assets

        if ($missing | is-not-empty) {
            gh release upload $tag ...$missing
        }

        $published.url
    } else {
        gh release create $tag --verify-tag --title $tag --notes-file $notes ...$arguments ...$manifest.upload_files ...$packages
    }

    if not $manifest.announcement_is_prerelease {
        let paths = $packages | path expand
        cd editors/vscode
        bun run vsce publish --oidc --skip-duplicate --packagePath ...$paths
        bun run ovsx publish --trusted-publishing --skip-duplicate --packagePath ...$paths
    }

    $release
}
