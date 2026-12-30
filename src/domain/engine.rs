//! Discovery, settings, and subprocesses share this launch catalog. Persist only the stable kind
//! and executable path.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Amp,
    Ask,
    AppServer,
    Acp,
    Claude,
    CodeArts,
    Oz,
    Pi,
    Rovo,
    Zulu,
}

/// The channel used on a session, independent of the UI language and message text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstructionMode {
    Developer,
    Acp,
    OpenCode,
    AppendFile,
    // Older versions inferred a binding from the release number alone.
    // Keep those histories readable without assuming that a binding exists.
    #[serde(rename = "kimi_agent")]
    UnverifiedKimiAgent,
    #[serde(rename = "kimi_agent_checked")]
    KimiAgent,
    Goose,
    #[default]
    Inline,
}

macro_rules! engines {
    ($($(#[$attr:meta])* $kind:ident, $title:literal, $badge:literal, $protocol:ident, [$($bin:literal),*], [$($arg:literal),*];)+) => {
        #[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
        pub enum Kind { $($(#[$attr])* $kind),+ }

        impl Kind {
            pub const ALL: &'static [Self] = &[$(Self::$kind),+];
            pub fn title(self) -> &'static str { match self { $(Self::$kind => $title),+ } }
            pub fn badge(self) -> &'static str { match self { $(Self::$kind => $badge),+ } }
            pub fn protocol(self) -> Protocol { match self { $(Self::$kind => Protocol::$protocol),+ } }
            pub fn programs(self) -> &'static [&'static str] { match self { $(Self::$kind => &[$($bin),*]),+ } }
            pub fn args(self) -> &'static [&'static str] { match self { $(Self::$kind => &[$($arg),*]),+ } }
        }
    };
}

// Preserve the order and serialized names of the first three entries. Native CLIs and their
// adapters take different arguments.
engines! {
    #[default]
    Codex, "Codex", "Co", AppServer, ["codex"], ["app-server"];
    Gemini, "Gemini CLI", "Ge", Acp, ["gemini"], ["--acp"];
    OpenCode, "OpenCode", "Op", Acp, ["opencode", "opencode2"], ["acp"];
    Claude, "Claude Code", "Cl", Claude, ["claude"], [];
    OpenClaude, "OpenClaude", "Oc", Claude, ["openclaude"], [];
    ClaudeAcp, "Claude Agent SDK (ACP)", "CA", Acp, ["claude-agent-acp", "claude-code-acp"], [];
    Cursor, "Cursor Agent", "Cu", Acp, ["cursor-agent", "agent"], ["acp"];
    Copilot, "GitHub Copilot CLI", "GH", Acp, ["copilot"], ["--acp", "--stdio"];
    Antigravity, "Antigravity", "Ag", Acp, ["agy", "antigravity"], ["acp", "--process-per-session"];
    Grok, "Grok Build", "Gr", Acp, ["grok"], ["agent", "stdio"];
    Kimi, "Kimi Code", "Ki", Acp, ["kimi"], ["acp"];
    Qwen, "Qwen Code", "Qw", Acp, ["qwen"], ["--acp"];
    Qoder, "Qoder CLI", "Qo", Acp, ["qodercli", "qoder"], ["--acp"];
    QoderCn, "Qoder CLI CN", "CN", Acp, ["qoderclicn", "qodercn"], ["--acp"];
    CodeBuddy, "CodeBuddy", "CB", Acp, ["codebuddy", "codebuddy-code", "cbc"], ["--acp"];
    Trae, "TRAE CLI", "Tr", Acp, ["traecli", "traex"], ["acp", "serve"];
    CodeArts, "Huawei CodeArts", "Hw", CodeArts, ["codearts"], [];
    Zulu, "Baidu Comate Zulu", "Zu", Zulu, ["zulu"], [];
    DeepSeek, "DeepSeek Harness", "DS", Acp, ["dsh"], ["--profile", "acp"];
    MiMo, "MiMo Code", "Mi", Acp, ["mimo"], ["acp"];
    MiniMax, "MiniMax Code", "MM", Acp, ["mcode", "code-acp"], ["acp"];
    Cline, "Cline", "CL", Acp, ["cline"], ["--acp"];
    Kilo, "Kilo Code", "Ko", Acp, ["kilo", "kilocode"], ["acp"];
    Kiro, "Kiro CLI", "Kr", Acp, ["kiro-cli"], ["acp"];
    Droid, "Factory Droid", "Dr", Acp, ["droid"], ["exec", "--output-format", "acp-daemon"];
    Auggie, "Augment Code", "Au", Acp, ["auggie"], ["--acp"];
    Devin, "Devin", "De", Acp, ["devin"], ["acp"];
    Goose, "Goose", "Go", Acp, ["goose"], ["acp"];
    Hermes, "Hermes Agent", "He", Acp, ["hermes"], ["acp"];
    Pi, "Pi", "Pi", Pi, ["pi"], ["--mode", "rpc"];
    Omp, "Oh My Pi", "OM", Acp, ["omp"], ["acp"];
    Muse, "Muse Code", "Mu", Acp, ["muse"], ["acp"];
    Vibe, "Mistral Vibe", "Vi", Acp, ["vibe-acp"], [];
    Junie, "JetBrains Junie", "Ju", Acp, ["junie"], ["--acp=true"];
    Crush, "Crush", "Cr", Acp, ["crush"], ["acp"];
    OpenHands, "OpenHands", "OH", Acp, ["openhands"], ["acp"];
    Blackbox, "BLACKBOX AI", "BB", Acp, ["blackbox"], ["--experimental-acp"];
    Aider, "Aider", "Ai", Ask, ["aider"], [];
    Continue, "Continue", "Cn", Ask, ["cn"], [];
    OpenClaw, "OpenClaw", "OC", Acp, ["openclaw"], ["acp"];
    Rovo, "Rovo Dev (ACLI)", "Rv", Rovo, ["acli"], ["rovodev", "serve"];
    Oz, "Warp Oz", "Oz", Oz, ["oz"], [];
    CommandCode, "Command Code", "CC", Acp, ["command-code", "commandcode", "cmdc", "cmd"], ["acp"];
    Autohand, "Autohand Code", "Ah", Acp, ["autohand", "autohand-code"], ["--acp"];
    Ante, "Ante", "An", Acp, ["ante-acp", "ante"], [];
    Prime, "Prime Agent", "Pr", Acp, ["prime-agent"], ["--mode", "acp"];
    Reasonix, "Reasonix", "Re", Acp, ["reasonix"], ["acp"];
    JCode, "JCode", "JC", Acp, ["jcode"], ["acp"];
    IFlow, "iFlow CLI", "iF", Acp, ["iflow"], ["--experimental-acp"];
    GitLab, "GitLab Duo", "GL", Acp, [
        "duo", "duo-darwin-arm64", "duo-darwin-x64-baseline", "duo-darwin-x64",
        "duo-linux-arm64", "duo-linux-x64", "duo-linux-x64-modern",
        "duo-windows-arm64", "duo-windows-x64-baseline", "duo-windows-x64-modern"
    ], ["acp"];
    Bob, "IBM Bob", "Bo", Acp, ["bob"], ["acp"];
    Cortex, "Snowflake Cortex Code", "Cx", Acp, ["cortex"], ["acp", "serve"];
    Stakpak, "Stakpak", "St", Acp, ["stakpak"], ["acp"];
    VtCode, "VT Code", "VT", Acp, ["vtcode"], ["acp"];
    Crow, "Crow CLI", "Cw", Acp, ["crow-cli"], ["acp"];
    DimCode, "DimCode", "Di", Acp, ["dimcode"], ["acp"];
    Dirac, "Dirac", "Da", Acp, ["dirac"], ["--acp"];
    Harn, "Harn", "Ha", Acp, ["harn"], ["serve", "acp"];
    Kimchi, "Kimchi", "Km", Acp, ["kimchi"], ["--mode", "acp"];
    Minion, "Minion Code", "Mn", Acp, ["minion-code"], ["acp"];
    Nova, "Nova", "No", Acp, ["nova"], ["acp"];
    Poolside, "Poolside", "Po", Acp, [
        "pool", "pool-darwin-arm64", "pool-darwin-amd64", "pool-darwin-x64",
        "pool-linux-arm64", "pool-linux-amd64", "pool-windows-arm64", "pool-windows-amd64"
    ], ["acp"];
    Sigit, "siGit Code", "Si", Acp, ["sigit"], ["--acp"];
    Neovate, "Neovate Code", "Ne", Acp, ["neovate"], ["acp"];
    AgentHarness, "a13n Harness UI", "A1", Acp, ["a13n-harness-ui"], ["acp"];
    Cuga, "CUGA", "CG", Acp, ["cuga-acp"], [];
    Empryo, "Empryo", "Em", Acp, ["empryo"], ["acp"];
    Imagera, "Imagera Code", "Im", Acp, ["imagera-code"], ["acp"];
    Inferpal, "Inferpal", "In", Acp, ["Inferpal.Host"], ["--acp"];
    Mercury, "Mercury CLI", "Me", Acp, ["mercury"], ["acp"];
    Nodecode, "Nodecode", "Nc", Acp, ["nodecode"], ["acp"];
    Octomind, "Octomind", "Oc", Acp, ["octomind"], ["acp"];
    PiN, "Piⁿ", "Pn", Acp, ["pi-n-acp"], [];
    Plurnk, "Plurnk", "Pl", Acp, ["plurnk"], ["acp"];
    Raven, "Raven", "Ra", Acp, ["raven"], ["acp"];
    Raxol, "Raxol", "Rx", Acp, ["raxol"], ["acp"];
    WrongStack, "WrongStack", "WS", Acp, ["wstack"], ["acp"];
    ZenCode, "ZenCODE", "Ze", Acp, ["zen"], ["--acp"];
    ZyCode, "zycode", "Zy", Acp, ["pi-agent-cli-lc"], [];
    Amp, "Amp", "Am", Amp, ["amp"], [];
    AmpAcp, "Amp (ACP)", "AA", Acp, ["amp-acp"], [];
    PiAcp, "Pi (ACP)", "PA", Acp, ["pi-acp"], [];
    CodexAcp, "Codex (ACP)", "CX", Acp, ["codex-acp"], [];
    ZCode, "ZCode (ACP)", "ZC", Acp, ["zcode-acp"], [];
    Glm, "GLM (ACP)", "GM", Acp, ["glm-acp-agent"], [];
    DeepAgents, "Deep Agents (ACP)", "DA", Acp, ["deepagents-acp"], [];
    Corust, "Corust (ACP)", "Ru", Acp, ["corust-agent-acp"], [];
    FastAgent, "Fast Agent (ACP)", "Fa", Acp, ["fast-agent-acp"], ["-x"];
    CustomAcp, "ACP · stdio", "AC", Acp, [], [];
    CustomSubcommand, "ACP · acp", "AC", Acp, [], ["acp"];
    CustomFlag, "ACP · --acp", "AC", Acp, [], ["--acp"];
}

impl Kind {
    /// Group choices by product while keeping the exact kind for launch and history. Keep
    /// regional editions and forks separate.
    pub fn product(self) -> Self {
        match self {
            Self::CodexAcp => Self::Codex,
            Self::ClaudeAcp => Self::Claude,
            Self::PiAcp => Self::Pi,
            Self::AmpAcp => Self::Amp,
            _ => self,
        }
    }

    pub fn product_title(self) -> &'static str {
        let title = self.product().title();
        title.strip_suffix(" (ACP)").unwrap_or(title)
    }

    pub fn variants(self) -> impl Iterator<Item = Self> {
        let product = self.product();
        Self::ALL
            .iter()
            .copied()
            .filter(move |k| k.product() == product)
    }

    pub fn has_alternatives(self) -> bool {
        self.variants().nth(1).is_some()
    }

    /// Share protocol names between command output and activity records.
    pub fn protocol_names(self) -> [&'static str; 2] {
        match self.protocol() {
            Protocol::AppServer => tr!(@all "App Server"),
            Protocol::Acp => ["ACP"; 2],
            Protocol::Amp | Protocol::Claude | Protocol::CodeArts | Protocol::Oz => {
                tr!(@all "Stream JSON")
            }
            Protocol::Zulu => ["JSON"; 2],
            Protocol::Pi => ["RPC"; 2],
            Protocol::Rovo => ["HTTP"; 2],
            Protocol::Ask => tr!(@all "CLI"),
        }
    }

    pub fn protocol_name(self) -> &'static str {
        self.protocol_names()[0]
    }

    pub fn protocol_label(self) -> &'static str {
        let [en, zh] = self.protocol_names();
        if crate::i18n::chinese() { zh } else { en }
    }

    /// Prefer collaboration and session resumption, then native support for dynamic tools,
    /// session control, or private threads.
    /// Otherwise prefer standard ACP when capabilities match. Installation order never breaks
    /// ties.
    pub(crate) fn priority(self) -> (bool, bool, u8, Self) {
        let rank = match self {
            Self::Codex | Self::Claude | Self::Pi | Self::Amp => 0,
            _ if self.protocol() == Protocol::Acp => 1,
            _ => 2,
        };
        (self.chat_only(), self.single_turn_chat(), rank, self)
    }

    pub fn launch_args(self, executable: &Path) -> &'static [&'static str] {
        // Ante ships a standalone ACP executable and a main command that forwards to it.
        if self == Self::Ante
            && (executable.ends_with("ante")
                || cfg!(windows)
                    && executable
                        .file_stem()
                        .is_some_and(|s| s.eq_ignore_ascii_case("ante")))
        {
            &["acp"]
        } else {
            self.args()
        }
    }

    pub fn single_turn_chat(self) -> bool {
        self.protocol() == Protocol::Ask || matches!(self, Self::Ante | Self::DeepAgents)
    }

    pub fn chat_only(self) -> bool {
        self.single_turn_chat()
            || matches!(self, Self::OpenClaw | Self::PiAcp | Self::Rovo | Self::Zulu)
    }

    pub fn display(self) -> String {
        self.label(self.title())
    }

    pub fn product_display(self) -> String {
        self.label(self.product_title())
    }

    fn label(self, title: &str) -> String {
        match self {
            _ if self.single_turn_chat() => tr!("{} · Single turn", title),
            _ if self.chat_only() => tr!("{} · Chat only", title),
            Self::Oz => tr!("{} · Single-turn collaboration", title),
            _ => title.to_owned(),
        }
    }

    pub fn program(self) -> &'static str {
        self.programs().first().copied().unwrap_or_default()
    }

    pub fn manual_only(self) -> bool {
        self.programs().is_empty()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Engine {
    pub kind: Kind,
    pub path: PathBuf,
}

impl Engine {
    pub fn same_product(&self, other: &Self) -> bool {
        if self.kind.manual_only() {
            self == other
        } else {
            self.kind.product() == other.kind.product()
        }
    }

    pub fn title(&self) -> &str {
        if self.kind.manual_only()
            && let Some(name) = self.path.file_name().and_then(|s| s.to_str())
        {
            return name;
        }
        self.kind.product_title()
    }

    pub fn display(&self) -> String {
        if self.kind.manual_only() {
            self.title().to_owned()
        } else {
            self.kind.product_display()
        }
    }
}
