#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);

const PLATFORM_PACKAGES = {
    "win32-x64": { pkg: "@purujeet/remember-code-win32-x64",bin: "bin/remember-code.exe" },
    "darwin-arm64": { pkg: "@purujeet/remember-code-darwin-arm64", bin: "bin/remember-code" },
    "linux-x64": { pkg: "@purujeet/remember-code-linux-x64", bin: "bin/remember-code" },
};

const key = `${process.platform}-${process.arch}`;
const target = PLATFORM_PACKAGES[key];

if (!target) {
    console.error(
        `[remember-code] No prebuilt npm binary for ${key} (supported: win32-x64, darwin-arm64, linux-x64).\n` + 
        `Install from source via Rust instead: cargo install remember-code`
    );
    process.exit(1);
}

let binPath;
try{
    binPath = require.resolve(`${target.pkg}/${target.bin}`);
}catch{
    console.error(
        `[remember-code] Missing platform package "${target.pkg}".\n`+
            `Reinstall without skipping optional dependencies: npm install -g remember-code`
    );
    process.exit(1);
}

const result = spawnSync(binPath, process.argv.slice(2), {
    stdio: "inherit",
});

if (result.error) {
    console.error(`[remember-code] Failed to start binary: ${result.error.message}`);
    process.exit(1);
}
if(result.signal) {
    process.kill(process.pid, result.signal);
}
process.exit(result.status ?? 1);