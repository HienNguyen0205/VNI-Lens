// Run the Tauri CLI with the local Rust toolchain on PATH.
// Terminals started before Rust/MinGW were added to PATH can't find `cargo`,
// so `npm run tauri dev` would fail with "cargo metadata: program not found".
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir, platform } from "node:os";
import { join } from "node:path";

const win = platform() === "win32";
const extra = [join(homedir(), ".cargo", "bin")];
if (win) {
  extra.push(
    process.env.VN_COPILOT_MINGW_BIN ?? "",
    join(process.env.LOCALAPPDATA ?? "", "Temp", "opencode", "toolchains", "mingw64", "bin"),
    "C:\\msys64\\mingw64\\bin",
  );
}

const pathKey = Object.keys(process.env).find((k) => k.toLowerCase() === "path") ?? "Path";
const sep = win ? ";" : ":";
const env = {
  ...process.env,
  [pathKey]: [...extra.filter((p) => p && existsSync(p)), process.env[pathKey]]
    .filter(Boolean)
    .join(sep),
};

const cli = join(process.cwd(), "node_modules", "@tauri-apps", "cli", "tauri.js");
const child = spawn(process.execPath, [cli, ...process.argv.slice(2)], { env, stdio: "inherit" });
child.on("exit", (code) => process.exit(code ?? 1));
