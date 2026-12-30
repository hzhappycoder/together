// Together prepends the per-turn endpoint, tool schemas and localized denial reason.
import { createConnection } from "node:net";
import { readFileSync, writeFileSync } from "node:fs";

function call(request) {
    return new Promise((resolve, reject) => {
        let reply = "";
        const socket = createConnection(endpoint, () => socket.write(JSON.stringify(request) + "\n"));
        socket.setEncoding("utf8");
        socket.on("data", chunk => { reply += chunk; });
        socket.on("end", () => resolve(reply.trim()));
        socket.on("error", reject);
    });
}

export default async function (pi) {
    const flag = process.argv.indexOf("--append-system-prompt");
    if (flag >= 0) {
        pi.on("session_start", (_event, ctx) => {
            // A switch can replace the session and its prompt. Report only
            // the count and session ID, never the prompt or work instructions.
            const id = ctx.sessionManager?.getSessionId?.();
            const prompt = ctx.getSystemPrompt?.();
            if (!id || typeof prompt !== "string" || !prompt.trim()) return;
            const body = readFileSync(process.argv[flag + 1], "utf8").trim().replaceAll("\r\n", "\n");
            const count = prompt.replaceAll("\r\n", "\n").split(body).length - 1;
            writeFileSync(new URL("./instruction-count", import.meta.url),
                JSON.stringify({ id, count }), { mode: 0o600 });
        });
    }
    for (const tool of tools) {
        pi.registerTool({
            name: tool.name,
            label: tool.name,
            description: tool.description,
            parameters: tool.inputSchema,
            async execute(_id, args) {
                const result = JSON.parse(await call({ name: tool.name, arguments: args }));
                if (result.isError) throw new Error(result.content[0].text);
                return { content: result.content, details: {} };
            },
        });
    }
    pi.on("tool_call", async (event, ctx) => {
        if (tools.some(t => t.name === event.toolName)) return;
        if (["read", "grep", "find", "ls"].includes(event.toolName)) return;
        if (!await ctx.ui.confirm(event.toolName, JSON.stringify(event.input, null, 2))) {
            return { block: true, reason: permissionDenied };
        }
    });
    await call({ method: "tools/list" });
}
