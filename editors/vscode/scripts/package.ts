import { $ } from "bun";

import { bundle, platform } from "./server.ts";

await $`bun run check`;
await $`bun test`;
await $`bun run build`;
await bundle(process.argv[2] === "--release");
const version = /@(\S+)$/u.exec((await $`cargo pkgid --locked -p instar-cli`.text()).trim())?.[1];

if (version === undefined) {
    throw new Error("Could not determine the bundled Instar version.");
}

await $`bun run vsce package ${version} --no-update-package-json --no-git-tag-version --target ${platform} --no-dependencies --out dist/${platform}.vsix`;
