// The real Node process must receive one intact JSON argument from the Windows launcher.
import assert from "node:assert/strict";
import { createConnection } from "node:net";

const index = process.argv.indexOf("--mcp-config");
assert.ok(index > 0);
const { command, args } = JSON.parse(process.argv[index + 1]).together;
assert.match(command, /\.exe$/i);
assert.equal(args[0], "--mcp");
assert.ok(args[1].startsWith("\\\\.\\pipe\\together-"));

let input = "";
process.stdin.setEncoding("utf8");
for await (const part of process.stdin) input += part;
assert.match(JSON.parse(input).message.content[0].text, /secret_input/);

const pipe = createConnection(args[1]);
pipe.setEncoding("utf8");
pipe.write(JSON.stringify({ name: "together_discover", arguments: {} }) + "\n");
let reply = "";
for await (const part of pipe) reply += part;
const discovery = JSON.parse(reply);
assert.equal(discovery.isError, false);
assert.match(discovery.content[0].text, /同伴/);

const session_id = "T-local";
console.log(JSON.stringify({ type: "system", subtype: "init", session_id, model: "demo" }));
console.log(JSON.stringify({ type: "result", subtype: "success", session_id, result: "ready", is_error: false }));
