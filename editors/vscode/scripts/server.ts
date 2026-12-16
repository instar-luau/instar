import { chmod, mkdir, mkdtemp, rename, rm } from "node:fs/promises";
import { basename, join, posix, resolve } from "node:path";

import { $ } from "bun";

import SevenZip from "7z-wasm";
import type { FileSystem } from "7z-wasm";

const root = resolve(import.meta.dir, "../../..");

const targets: Readonly<Record<string, string>> = {
    "win32-x64": "x86_64-pc-windows-msvc",
    "win32-arm64": "aarch64-pc-windows-msvc",
    "linux-x64": "x86_64-unknown-linux-gnu",
    "linux-arm64": "aarch64-unknown-linux-gnu",
    "darwin-x64": "x86_64-apple-darwin",
    "darwin-arm64": "aarch64-apple-darwin",
};

const host = `${process.platform}-${process.arch}`;
const requested = process.env["TARGET"] ?? targets[host];

const selection = Object.entries(targets).find(
    ([, target]: readonly [string, string]) => target === requested,
);

if (selection === undefined) {
    throw new Error(`Unsupported Instar platform: ${requested ?? host}.`);
}

export const [platform, target] = selection;

function listFiles(
    filesystem: Readonly<Pick<FileSystem, "readdir" | "lstat" | "isDir" | "isFile">>,
): string[] {
    const directories = ["/output"];
    const files: string[] = [];

    for (const directory of directories) {
        for (const name of filesystem.readdir(directory)) {
            if (name === "." || name === "..") {
                continue;
            }

            const path = posix.join(directory, name);
            const { mode } = filesystem.lstat(path);

            if (filesystem.isDir(mode)) {
                directories.push(path);
            } else if (filesystem.isFile(mode)) {
                files.push(path);
            }
        }
    }

    return files;
}

async function extract(
    contents: Readonly<ArrayLike<number>>,
    archiveName: string,
    filename: string,
): Promise<{ executable: Uint8Array; license: Uint8Array }> {
    const archive = await SevenZip();
    const input = `/${archiveName}`;
    archive.FS.writeFile(input, new Uint8Array(contents));
    const sources = [input];

    if (archiveName.endsWith(".tar.xz")) {
        sources.push(`/output/${archiveName.slice(0, -3)}`);
    }

    for (const source of sources) {
        archive.callMain(["x", source, "-o/output", "-y"]);

        if (process.exitCode !== 0) {
            throw new Error(`Could not extract ${source}.`);
        }
    }

    const files = listFiles(archive.FS);
    const executables = files.filter((path) => posix.basename(path) === filename);
    const [file] = executables;

    if (executables.length !== 1 || file === undefined) {
        throw new Error(`Expected one ${filename} in the Instar archive.`);
    }

    const license = posix.join(posix.dirname(file), "LICENSE");

    if (!files.includes(license)) {
        throw new Error("The Instar archive is missing its license.");
    }

    return { executable: archive.FS.readFile(file), license: archive.FS.readFile(license) };
}

async function build(filename: string): Promise<{ executable: Uint8Array; license: Uint8Array }> {
    const directory = join(root, "target");

    await $`cargo build --locked --release -p instar-cli --target ${target} --target-dir ${directory}`.cwd(
        root,
    );

    return {
        executable: await Bun.file(join(directory, target, "release", filename)).bytes(),
        license: await Bun.file(join(root, "LICENSE")).bytes(),
    };
}

export async function bundle(release = false): Promise<void> {
    const filename = platform.startsWith("win32") ? "instar.exe" : "instar";
    const suffix = platform.startsWith("win32") ? "zip" : "tar.xz";
    const archive = join(root, "target", "distrib", `instar-cli-${target}.${suffix}`);

    const contents = release
        ? await extract(await Bun.file(archive).bytes(), basename(archive), filename)
        : await build(filename);

    const destination = resolve(import.meta.dir, "../server");
    await mkdir(destination, { recursive: true });
    const temporary = await mkdtemp(join(destination, ".bundle-"));

    try {
        const executable = join(temporary, filename);
        const license = join(temporary, "LICENSE");
        await Bun.write(executable, contents.executable);
        await Bun.write(license, contents.license);

        await chmod(executable, 0o755);
        await rename(license, join(destination, "LICENSE"));
        await rename(executable, join(destination, filename));

        await rm(join(destination, filename === "instar" ? "instar.exe" : "instar"), {
            force: true,
        });
    } finally {
        await rm(temporary, { recursive: true, force: true });
    }
}

if (import.meta.main) {
    await bundle();
}
