// The server image only sees whitelisted files. Catch omissions even when
// Cargo can resolve a #[path] through a local full-workspace checkout.
import assert from "node:assert/strict";
import {readFileSync, readdirSync} from "node:fs";
import {dirname, posix} from "node:path";
import {fileURLToPath} from "node:url";
import test from "node:test";

test("server image includes every shared Rust source imported by path", () => {
    const root = new URL("../../crates/quill_server/", import.meta.url);
    const read = path => readFileSync(new URL(path, root), "utf8");
    const recipe = read("Containerfile").split(/\r?\n/);
    const include = read("Containerfile.dockerignore").split(/\r?\n/);
    const src = fileURLToPath(new URL("src/", root));
    const required = new Set();
    for (const file of readdirSync(src, {recursive:true})) {
        if (!file.endsWith(".rs")) continue;
        const path = "src/" + file.replaceAll("\\", "/");
        for (const [, reference] of read(path).matchAll(/#\[path\s*=\s*"([^"]+)"\]/g)) {
            const relative = posix.join(dirname(path), reference);
            if (relative.startsWith("../")) required.add(relative.slice(3));
        }
    }
    assert.ok(required.has("quill_design/src/pf2e.rs"));
    for (const file of required) {
        assert.ok(include.includes("!crates/" + file), "Missing context input " + file);
        assert.ok(recipe.includes("COPY crates/" + file + " /build/" + file), "Missing COPY for " + file);
    }
});
