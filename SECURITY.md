# Security policy

[简体中文](#安全策略)

## Report a vulnerability

Use **Report a vulnerability** under **Security and quality** in the upstream Together repository when [GitHub private reporting](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/report-privately) is enabled. If the button is missing, open a public issue asking only for a private contact. Wait for a private channel before sharing details. Do not post reproduction steps, logs or sensitive data in a public issue, discussion or pull request.

Include the following in your private report.

- The affected commit or release, operating system and architecture. For an engine issue, include the CLI version and connection type from the [catalog](ENGINES.md#discovery-catalog).
- The minimum steps to reproduce with fictional data in a disposable workspace. Describe which agent, conversation, working directory and approval settings were involved.
- What you expected, what happened and who could be affected. State whether you used a test fixture, a local model endpoint or a live provider.

Remove tokens, account names, private paths, messages and attachment contents. Do not send a full Together profile, CLI configuration or session file. If a credential was exposed, revoke or rotate it with the provider.

## Scope and safe testing

Include problems with unintended message delivery, access to another conversation, local collaboration endpoints, permission prompts, launching or stopping processes, and handling stored data. For a flaw in a third-party CLI or service, also use that project's private reporting channel.

Together stores local history, drafts, attachments and activity logs in plain text. Test with a fresh [data folder](README.md#data-and-permissions) and a separate workspace. Setting `TOGETHER_HOME` changes where Together looks for its data. Engines still use their own accounts, configuration and permissions. They can modify files, contact providers and incur costs. See the [approval differences](ENGINES.md#capability-matrix) before running a task.

The default [test suite](CONTRIBUTING.md#local-checks) uses local fixtures. Prefer it for reproductions. If possible, check whether the problem also occurs on the latest `main` and include the original affected version even if you cannot retest.

## 安全策略

### 私下报告安全问题

如果 Together 原始仓库已启用 [GitHub 私密漏洞报告](https://docs.github.com/zh/code-security/how-tos/report-and-fix-vulnerabilities/report-privately)，请在 **Security and quality** 中选择 **Report a vulnerability**。找不到按钮时，可以在公开 Issue 中只询问私下联系方式。获得私密渠道后再提供详情。请勿在公开 Issue、讨论或拉取请求中发布复现步骤、日志或敏感数据。

请在私密报告中提供以下信息。

- 受影响的提交或版本、操作系统及处理器架构。涉及引擎时，请注明 CLI 版本和[接入方式](ENGINES.md#discovery-catalog)。
- 在临时工作空间中使用虚构数据复现的最少步骤。说明涉及的成员、对话、工作目录和授权设置。
- 预期行为、实际结果和影响范围。说明使用的是测试替身、本地模拟模型还是在线服务。

请移除令牌、账号、私人路径、消息和附件内容。不要发送整个 Together 数据目录、CLI 配置或会话文件。如果凭据已泄露，请在对应服务中撤销或更换。

### 报告范围与测试注意事项

如发现消息发错对象、跨对话访问、本地协作连接、授权提示、进程启停或数据存储方面的安全问题，请私下报告。如果问题出在第三方 CLI 或服务，也请通过对应项目的私密渠道报告。

Together 会在本机以明文保存历史、草稿、附件和工作记录。请使用全新的[数据目录](README.zh-CN.md#数据与权限)和独立工作空间测试。`TOGETHER_HOME` 只改变 Together 查找数据的位置。引擎仍使用自己的账号、配置和权限，可能修改文件、访问远程服务并产生费用。运行任务前，请查看[不同接入方式的授权范围](ENGINES.md#capability-matrix)。

建议优先使用[默认测试](CONTRIBUTING.md#local-checks)中的本地测试替身复现。条件允许时，请在最新的 `main` 分支复查。即使无法复查，也请提供最初受影响的版本。
