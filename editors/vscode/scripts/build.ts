import { readdir } from "node:fs/promises";
import { basename, join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
const grammarDirectory = resolve(root, "node_modules/textmate-luau");

const result = await Bun.build({
    entrypoints: [join(root, "src/extension.ts")],
    target: "node",
    format: "cjs",
    external: ["vscode"],
    outdir: join(root, "dist"),
    naming: "extension.cjs",
    sourcemap: "linked",
    metafile: true,
});

if (result.metafile === undefined) {
    throw new Error("The extension build did not produce dependency information.");
}

await Bun.write(join(root, "dist/grammar.json"), Bun.file(join(grammarDirectory, "grammar.json")));

const dependencies = new Set<string>();

for (const filename of Object.keys(result.metafile.inputs)) {
    const directory = /^(?<directory>.*[\\/]node_modules[\\/](?:@[^\\/]+[\\/])?[^\\/]+)[\\/]/u.exec(
        resolve(filename),
    )?.groups?.["directory"];

    if (directory !== undefined) {
        dependencies.add(directory);
    }
}

const notices = await Promise.all(
    [...dependencies].toSorted().map(async (directory) => {
        const files = await readdir(directory);
        const licenses = files.filter((file) => /^licen[cs]e(?:\.(?:txt|md))?$/iu.test(file));

        if (licenses.length === 0) {
            throw new Error(`Missing license for bundled dependency ${basename(directory)}.`);
        }

        return Promise.all(
            licenses.map(
                async (license) =>
                    `${basename(directory)}\n\n${await Bun.file(join(directory, license)).text()}`,
            ),
        );
    }),
);

await Bun.write(
    join(root, "dist/LICENSE"),
    [
        `textmate-luau\n\n${await Bun.file(join(grammarDirectory, "LICENSE")).text()}`,
        ...notices.flat(),
    ].join("\n\n"),
);
