// Exercise the generated extension with Node's actual local transport.
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";

const { default: register } = await import(pathToFileURL(process.argv[2]).href);
const tools = new Map();
await register({
    registerTool(tool) { tools.set(tool.name, tool); },
    on() {},
});
const discover = tools.get("together_discover");
assert.ok(discover);
const result = await discover.execute("call-1", {});
assert.match(result.content[0].text, /同伴/);
