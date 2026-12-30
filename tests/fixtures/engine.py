#!/usr/bin/env python3
"""Local protocol fixture. No provider requests, no credentials."""
import json, os, signal, subprocess, sys, time

def read():
    return json.loads(input())

def write(**obj):
    print(json.dumps(obj), flush=True)

def wait_file(name):
    deadline = time.monotonic() + 20
    while not os.path.exists(name):
        assert time.monotonic() < deadline, name
        time.sleep(.02)

def tool(action, **args):
    write(id=101, method="item/tool/call", params=dict(tool="together_"+action, arguments=args))
    response = read()["result"]
    assert response["success"], response
    return json.loads(response["contentItems"][0]["text"])

for line in sys.stdin:
    req = json.loads(line)
    method = req["method"]
    if "id" not in req:
        continue
    def reply(**result):
        write(id=req["id"], result=result)
    p = req["params"]
    if method == "initialize":
        reply(protocolVersion=1,agentCapabilities=dict(loadSession=True))
    elif method == "account/read":
        reply(requiresOpenaiAuth=False)
    elif method == "config/read":
        reply(config=dict(model="fake", model_reasoning_effort="low"))
    elif method == "model/list":
        reply(data=[dict(model="fake",supportedReasoningEfforts=[dict(reasoningEffort="low")])])
    elif method == "thread/start":
        assert not p.get("ephemeral", False)
        assert len(p["dynamicTools"]) == 9
        assert any(t["name"] == "together_progress" for t in p["dynamicTools"])
        assert os.path.samefile(os.getcwd(),p["cwd"])
        reply(thread={"id":"ctx"},model="fake")
    elif method == "thread/resume":
        if p["threadId"] == "expired":
            write(id=req["id"],error={"code":-32000,"message":"thread not found"})
            continue
        assert p["threadId"]=="ctx"
        reply(thread={"id":"ctx"},model="fake")
    elif method == "turn/start":
        assert p.get("effort","low")=="low"
        reply(turn={"id":"turn"})
        messages=json.loads(p["input"][0]["text"])["new_messages"]
        text=messages[0]["text"]
        if messages[-1].get("type") == "wrap_up_review":
            draft = messages[-1].get("unsent_draft")
            if draft == "draft":
                assert messages[0]["text"] == "corrected finding", messages
                text = "consolidated"
            elif draft:
                text = draft
            else:
                text = "## 巡检结论\n\n服务已恢复，仍需值班人员复核两个未同步的相册。\n\n- 运维检查与同步复核清单已合并到巡检报告。\n- 未获授权查看的相册已标为待核实。"
        elif text in ("wrap-ok", "wrap-unsupported", "wrap-stop", "wrap-acp", "wrap-local", "wrap-command"):
            tool("direct", to=2, text="peer-" + text)
            if text == "wrap-command":
                wait_file("wrap-now")
            text = "draft"
        elif text.startswith("peer-wrap-"):
            if text == "peer-wrap-command":
                op = dict(type="commandExecution", id="A", command="writing-report")
                write(method="item/started", params=dict(item=op))
                wait_file("check")
                # Request a read while the operation is in progress. A premature steer
                # would arrive before the tool response.
                assert "wrap_up" in tool("history")
                write(method="item/completed", params=dict(item=dict(op, exitCode=0)))
            steer = read()
            assert steer["method"] == "turn/steer", steer
            assert steer["params"]["expectedTurnId"] == "turn" and steer["params"]["threadId"] == "ctx"
            assert "together_direct" in steer["params"]["input"][0]["text"]
            if text == "peer-wrap-unsupported":
                write(id=steer["id"], error={"code": -32601, "message": "not supported"})
            else:
                write(id=steer["id"], result={"turnId": "turn"})
            if text == "peer-wrap-stop":
                write(method="item/started",params={"item":{"type":"commandExecution","id":"A","command":"holding"}})
                assert read()["method"] == "turn/interrupt"
                write(method="turn/completed",params={"turn":{"id":"turn","status":"interrupted"}})
                continue
            result = tool("direct", to=1, text="corrected finding")
            assert "wrap_up" in result
            text = "[SILENT]"
        elif text == "请核对今天的生产巡检结果":
            tool("direct", to=2, text="检查日志和批处理结果")
            text = """[UPDATE]
## 同步通知出现延迟

今天上午有一批同步通知超过预期时间，运维专家正在核对重试记录。请先保留原始批次，避免重复提交。

## 已核对的范围

- 相册首页可以访问，登录与查询请求正常。
- 同步接口在上午出现过一段超时，当前请求已恢复。
- 通知队列仍有少量记录需要核实最终状态。
- 定时任务已经运行，还需要核对具体批次。

## 影响范围

目前只确认了通知延迟。尚无足够证据判断是否影响相册同步，不能仅凭接口恢复就认定所有记录都已处理。

## 正在核实

1. 按批次对照通知发送时间和收到回执的时间。
2. 区分已经自动重试成功的记录与仍待人工确认的记录。
3. 核查客户端是否收到重复通知。
4. 把没有权限核对的项目单独列入报告。

我会在核实后统一说明结论和待处理事项。"""
        elif text == "检查日志和批处理结果":
            for name, report in [("risk", "还有两个相册未同步"), ("ready", "已核对所有记录")]:
                wait_file(name)
                tool("direct", to=1, text=report)
            steer = read()
            assert steer["method"] == "turn/steer"
            write(id=steer["id"], result={"turnId": "turn"})
            wait_file("finish")
            text = "[SILENT]"
        elif text == "还有两个相册未同步":
            text = "[UPDATE]\n## 需要复核同步结果\n\n有两个相册尚未同步，暂时不能确认已全部恢复。请值班人员核实以下内容。\n\n" + "\n\n".join(
                f"{i}. {label}。" for i, label in enumerate([
                    "检查批次编号与同步时间", "核对重试结果", "确认客户端是否收到通知",
                    "如有失败，保留原始错误信息", "将核实结果补充到巡检报告", "确认是否需要人工处理",
                    "记录后续处理人", "核对处理时间", "确认同步影响范围", "更新交接记录"], 1))
        elif text == "已核对所有记录":
            text = "[WRAP_UP]"
        elif text.startswith("permission"):
            req_id = 190
            params = dict(threadId="ctx", turnId="turn", itemId="tool-a",
                          reason="检查项目状态", command="git status --short",
                          availableDecisions=["accept", "decline"])
            method = "item/commandExecution/requestApproval"
            if text == "permission-secret":
                params["command"]="api_key=PRIVATE_VALUE"
            if text == "permission-file":
                method = "item/fileChange/requestApproval"
                write(method="item/started",params={"item":{"type":"fileChange","id":"tool-a",
                    "changes":[dict(path="example.txt",diff="+ example")]}})
            write(id=req_id,method=method,params=params)
            response=read()
            if response.get("method") == "turn/interrupt":
                write(method="turn/completed",params={"turn":{"id":"turn","status":"interrupted"}})
                continue
            assert response["id"] == req_id
            text=response["result"]["decision"]
        if text=="hold":
            # A descendant holds a loopback port until the whole tree is stopped.
            helper = subprocess.Popen([sys.executable, "-c",
                "import socket,time,signal; signal.signal(signal.SIGTERM,signal.SIG_IGN); "
                "s=socket.socket(); s.bind(('127.0.0.1', 0)); s.listen(); "
                "print(s.getsockname()[1],flush=True); time.sleep(30)"],
                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True)
            with open("helper-port", "w") as port:
                port.write(helper.stdout.readline())
            signal.signal(signal.SIGTERM,signal.SIG_IGN)
            write(method="item/started",params={"item":{"type":"commandExecution","id":"A","command":"hold"}})
            time.sleep(10)
        if text in ("codex-ack", "codex-stale"):
            write(method="item/started",params={"item":{"type":"commandExecution","id":"A","command":"wait"}})
            stop=read()
            assert stop["method"]=="turn/interrupt"
            write(id=stop["id"],result={})
            time.sleep(.1)
            write(method="turn/completed",params={"threadId":"ctx","turn":{
                "id":"turn" if text=="codex-ack" else "stale", "status":"interrupted"}})
            continue
        if text=="live-codex":
            write(method="item/started", params=dict(threadId="ctx", turnId="turn",
                item=dict(type="reasoning", id="live", summary=[])))
            wait_file("complete-summary")
            write(method="item/completed", params=dict(threadId="ctx", turnId="turn",
                item=dict(type="reasoning", id="live", summary=["Checking the baseline."], content=["PRIVATE"])))
            wait_file("finish-live")
            text="done"
        if text=="请进行今日的系统巡检":
            tool("direct",to=2,text="请核对今天的告警，说明依据和还需核实的事项。")
            text="[SILENT]"
        if text=="team-events":
            write(method="error", params=dict(willRetry=True, error=dict(message="temporary outage")))
            write(method="item/completed", params=dict(threadId="wrong",
                item=dict(type="reasoning", summary=["PRIVATE_WRONG_SESSION"])))
            write(method="item/started", params=dict(item=dict(type="reasoning", id="s", summary=[])))
            for _ in range(2):
                write(method="item/completed", params=dict(item=dict(type="reasoning", id="s",
                    summary=["Review the baseline.", "api_key=PRIVATE_SECRET"], content=["PRIVATE_RAW"])))
            write(method="turn/plan/updated", params=dict(plan=[dict(step="Check results", status="inProgress")]))
            write(method="item/completed", params=dict(item=dict(type="agentMessage",
                phase="commentary", text="Reading the report.")))
            call = dict(type="commandExecution", id="read", command="cat report",
                commandActions=[dict(type="read",name="report")])
            write(method="item/started", params=dict(item=call))
            write(method="item/completed", params=dict(item=dict(call, exitCode=0, aggregatedOutput="42 rows")))
            tool("direct", to=2, text="team-events-acp")
            text="[SILENT]"
        if text=="delegate-wait":
            tool("direct",to=2,text="codex-ack")
            text="[SILENT]"
        elif text=="delegate-fail":
            tool("direct",to=2,text="peer-error")
            text="[SILENT]"
        elif text=="peer-error":
            write(method="turn/completed",params={"turn":{"id":"turn","status":"failed",
                "error":{"message":"peer check failed"}}})
            continue
        elif text=="start":
            assert tool("discover")["agents"][0]["name"]=="同伴"
            tool("direct",to=2,text="帮忙检查")
            text="[SILENT]"
        elif text=="start-group":
            room = tool("create", title="相册 · Review", members=[2, 3])
            tool("post", room=room["room"], text="请核对照片数量", mention=[2])
            text="[SILENT]"
        elif text=="证据":
            text="已核对"
        elif text=="slow":
            time.sleep(0.6)
        elif len(messages)>1 and messages[-1].get("type") != "wrap_up_review":
            text=str(len(messages))+" 条"
        write(method="item/completed",params={"item":{"type":"reasoning","content":["PRIVATE"]}})
        write(method="item/completed",params={"item":{"type":"agentMessage","phase":"final_answer","text":text}})
        write(method="turn/completed",params={"turn":{"id":"turn","status":"completed"}})
    elif method in ("session/new","session/load"):
        if p.get("sessionId") == "expired":
            write(id=req["id"],error={"code":-32000,"message":"session not found"})
            continue
        if not p["mcpServers"]:
            # Discovery probes and model listing run without access to the user's task.
            reply(sessionId="acp", configOptions=[dict(id="model", currentValue="acp-test",
                options=[dict(value="acp-test"), dict(value="acp-reasoning")])])
            continue
        server=p["mcpServers"][0]
        reply(sessionId="acp")
    elif method == "session/set_config_option":
        assert p["configId"] == "model" and p["value"] == "acp-reasoning"
        reply(configOptions=[dict(id="model", currentValue="acp-reasoning"),
            dict(id="effort", currentValue="medium", options=[dict(value="medium"), dict(value="high")])])
    elif method=="session/prompt":
        if "acp-permission" in p["prompt"][0]["text"]:
            write(id=191,method="session/request_permission",params=dict(
                sessionId="acp", toolCall={"title":"read", "rawInput":{"path":"example.txt"}},
                options=[dict(kind="allow_always",optionId="always"),dict(kind="allow_once",optionId="once")]))
            response=read()
            if response.get("method")=="session/cancel":
                reply(stopReason="cancelled")
                continue
            outcome=response["result"]["outcome"]
            text=outcome.get("optionId","decline")
            write(method="session/update",params=dict(sessionId="acp",update=dict(sessionUpdate="agent_message_chunk",content=dict(type="text",text=text))))
            reply(stopReason="end_turn")
            continue
        if "acp-alone" in p["prompt"][0]["text"]:
            write(method="session/update",params=dict(sessionId="acp",update=dict(sessionUpdate="agent_message_chunk",content=dict(type="text",text="acp-alone"))))
            reply(stopReason="end_turn")
            continue
        if "_ack" in p["prompt"][0]["text"]:
            title = "wait"
            if "script_with_ack" in p["prompt"][0]["text"]:
                title = "execute demo.py\n" + "    print('example')\n" * 73
            write(method="session/update",params=dict(sessionId="acp",update=dict(sessionUpdate="tool_call",toolCallId="run",title=title)))
            assert read()["method"]=="session/cancel"
            if "wrong_ack" in p["prompt"][0]["text"]:
                write(id=req["id"],error=dict(code=-32000,message="not confirmed"))
            elif "with_ack" in p["prompt"][0]["text"]:
                reply(stopReason="cancelled")
            else:
                time.sleep(5)
            continue
        # Cargo's test harness replaces current_exe. Use the sibling app binary.
        command = server["command"]
        if os.path.basename(os.path.dirname(command))=="deps":
            server["command"]=os.path.join(os.path.dirname(os.path.dirname(command)), "together.exe" if os.name == "nt" else "together")
        sub=subprocess.Popen([server["command"]]+server["args"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding="utf-8")
        def mcp(method,params):
            sub.stdin.write(json.dumps(dict(id=1,method=method,params=params))+"\n")
            sub.stdin.flush()
            return json.loads(sub.stdout.readline())["result"]
        mcp("initialize",{"protocolVersion":"2025-06-18"})
        tools = mcp("tools/list",{})["tools"]
        assert len(tools) == 9
        assert any(t["name"] == "together_progress" for t in tools)
        if "帮忙检查" in p["prompt"][0]["text"]:
            assert "Your ID in this Together task" in p["prompt"][0]["text"]
            assert tools[0]["description"].startswith("Find other agents")
        def update(event, **fields):
            write(method="session/update", params=dict(sessionId="acp", update=dict(sessionUpdate=event, **fields)))
        if "请核对今天的告警，说明依据和还需核实的事项。" in p["prompt"][0]["text"]:
            for i, title in enumerate(["date", "ls reports/", "cat reports/summary.txt"]):
                update("tool_call", toolCallId=str(i), kind="execute", title=title)
                update("tool_call_update", toolCallId=str(i), status="completed")
            write(method="session/update", params=dict(sessionId="other", update=dict(
                sessionUpdate="agent_thought_chunk", content=dict(type="text", text="PRIVATE_OTHER"))))
            wait_file("begin-thinking")
            for _ in range(5):
                update("agent_thought_chunk", content=dict(type="text", text="PRIVATE_ACP"))
            wait_file("begin-command")
            update("tool_call", toolCallId="next", kind="execute", title="cat reports/alerts.log")
            wait_file("end-command")
            update("tool_call_update", toolCallId="next", status="completed", rawOutput="2 alerts")
            report = "今天有两条告警。汇总表里没有恢复时间，接下来会对照日志核实影响范围。"
            result = mcp("tools/call",dict(name="together_progress",arguments={"text":report}))
            assert not result["isError"] and json.loads(result["content"][0]["text"])["entry"] > 0
            update("agent_message_chunk", content=dict(type="text", text="核对完毕。"))
            wait_file("finish-live")
        if "team-events-acp" in p["prompt"][0]["text"]:
            update("agent_thought_chunk", content=dict(type="text", text="PRIVATE_ACP"))
            update("plan", entries=[dict(content="Verify rows", status="pending")])
            update("agent_message_chunk", content=dict(type="text", text="先核对"))
            write(method="session/update", params=dict(sessionId="other", update=dict(
                sessionUpdate="agent_message_chunk", content=dict(type="text", text="PRIVATE_OTHER"))))
            update("agent_message_chunk", content=dict(type="text", text="请求数。"))
            update("tool_call", toolCallId="read", kind="read", title="Load rows", rawInput={"limit": 42})
            update("tool_call_update", toolCallId="read", status="completed", rawOutput="Verified")
            update("agent_message_chunk", content=dict(type="text", text="再核对失败数。"))
            update("tool_call", toolCallId="find", kind="search", title="Find errors")
            update("tool_call_update", toolCallId="find", status="completed", rawOutput="No matches")
            update("agent_message_chunk", content=dict(type="text", text="检查结束。"))
        if "peer-wrap-acp" in p["prompt"][0]["text"]:
            wait_file("finish")
            result=mcp("tools/call",dict(name="together_history",arguments={}))
            assert "wrap_up" in json.loads(result["content"][0]["text"])
            assert mcp("tools/call",dict(name="together_create",arguments={"members":[1],"title":"more"}))["isError"]
            report="corrected finding"
        else:
            report="证据"
        assert not mcp("tools/call",dict(name="together_direct",arguments={"to":1,"text":report}))["isError"]
        sub.stdin.close()
        sub.wait()
        reply(stopReason="end_turn")
    else:
        raise ValueError(method)
