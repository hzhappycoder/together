// No prompt content leaves the isolated test process.
import { readFileSync, writeFileSync } from "node:fs";

export default function (pi) {
    pi.on("session_start", (_event, ctx) => {
        const current = ctx.getSystemPrompt?.();
        // Pi returns text, while Oh My Pi can return a list of sections.
        const prompt = Array.isArray(current) ? current.join("\n") : current;
        if (typeof prompt !== "string" || !prompt.trim()) return;
        const marker = readFileSync(new URL("./check.md", import.meta.url), "utf8");
        const count = prompt.split(marker).length - 1;
        writeFileSync(new URL("./count", import.meta.url), String(count), { mode: 0o600 });
    });
}
