//! The state of the status box (see `spec/tui-status.md`, "Status box"): its three
//! tabs, the last `session_status` answer, the `global_stats` answers by
//! range, the last `mcp_status` answer (RFC 0057), the scroll positions, and
//! whether to ask again. `App` asks; `view::status_box` draws it.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::events::State;
use crate::protocol::{GlobalStats, McpServerInfo, Range, SessionStatus};

/// From this age on, the title says how old a global answer is.
pub const OLD: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The attached or named session, as `/status` shows it.
    Session,
    /// All sessions of the server, as `/stats` shows them.
    Global,
    /// The MCP servers of the user file, as `/mcp` shows them (RFC 0057).
    Mcp,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Session, Tab::Global, Tab::Mcp];

    fn index(self) -> usize {
        match self {
            Tab::Session => 0,
            Tab::Global => 1,
            Tab::Mcp => 2,
        }
    }
}

/// A `global_stats` answer and when it came.
#[derive(Debug, Clone, PartialEq)]
pub struct Counted {
    pub stats: Box<GlobalStats>,
    pub at: Instant,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatusBox {
    pub tab: Tab,
    /// The session shown.
    pub name: String,
    /// `None` until the first answer.
    pub status: Option<Box<SessionStatus>>,
    /// The first line shown of the tab in use.
    pub top: usize,
    /// The largest `top`, from the last frame.
    pub max_top: usize,
    /// The first line of each tab, kept while it is not shown.
    tops: [usize; 3],
    /// A `session_status` request is on its way.
    pub asking: bool,
    /// An event changed what it shows: ask again at the next tick.
    pub stale: bool,
    /// The range of the Global tab.
    pub range: Range,
    /// The last answer per range.
    pub global: HashMap<Range, Counted>,
    /// The ranges asked for and not answered yet.
    pub global_asking: HashSet<Range>,
    /// The error of a range that has no answer.
    pub global_error: Option<String>,
    /// A background command to stop, once the user says yes (RFC 0046).
    pub confirm: Option<(String, String)>,
    /// What the last stop request answered, when it failed.
    pub notice: Option<String>,
    /// The last `mcp_status` answer; `None` until the first.
    pub mcp: Option<Vec<McpServerInfo>>,
    /// An `mcp_status`, `mcp_restart` or `mcp_stop` is on its way.
    pub mcp_asking: bool,
    /// The process chosen on the MCP tab.
    pub mcp_selected: usize,
    /// The error of the last MCP request, or the processes a restart did
    /// not start.
    pub mcp_error: Option<String>,
}

impl StatusBox {
    /// The box on the Session tab; it asks for the session's status.
    pub fn new(name: String) -> StatusBox {
        StatusBox {
            tab: Tab::Session,
            name,
            status: None,
            top: 0,
            max_top: 0,
            tops: [0; 3],
            asking: true,
            stale: false,
            range: Range::default(),
            global: HashMap::new(),
            global_asking: HashSet::new(),
            global_error: None,
            confirm: None,
            notice: None,
            mcp: None,
            mcp_asking: false,
            mcp_selected: 0,
            mcp_error: None,
        }
    }

    /// The box on the MCP tab; the session's status is asked for once its
    /// tab is shown.
    pub fn mcp(name: String) -> StatusBox {
        StatusBox {
            tab: Tab::Mcp,
            asking: false,
            ..StatusBox::new(name)
        }
    }

    /// Whether to ask for the MCP servers: on the MCP tab, with no answer
    /// yet or while one starts, but never twice at a time.
    pub fn mcp_due(&self) -> bool {
        self.tab == Tab::Mcp
            && !self.mcp_asking
            && self
                .mcp
                .as_ref()
                .is_none_or(|servers| servers.iter().any(|s| s.state == "starting"))
    }

    /// Takes an MCP answer; the choice stays on the list.
    pub fn set_mcp(&mut self, servers: Vec<McpServerInfo>) {
        self.mcp_selected = self.mcp_selected.min(servers.len().saturating_sub(1));
        self.mcp = Some(servers);
    }

    /// The process chosen on the MCP tab.
    pub fn mcp_chosen(&self) -> Option<&McpServerInfo> {
        self.mcp.as_ref()?.get(self.mcp_selected)
    }

    /// Moves the choice on the MCP tab by `by`, stopping at the ends.
    pub fn mcp_step(&mut self, by: isize) {
        let len = self.mcp.as_ref().map_or(0, Vec::len);
        let at = self.mcp_selected.saturating_add_signed(by);
        self.mcp_selected = at.min(len.saturating_sub(1));
    }

    /// The box on the Global tab with `range`; the session's status is
    /// asked for once its tab is shown.
    pub fn global(name: String, range: Range) -> StatusBox {
        StatusBox {
            tab: Tab::Global,
            asking: false,
            range,
            ..StatusBox::new(name)
        }
    }

    /// Whether to ask for the session's status now: once its tab is shown
    /// without an answer, after an event that changed it, and every tick
    /// while the session works, but never twice at a time.
    pub fn due(&self) -> bool {
        if self.asking || self.tab != Tab::Session {
            return false;
        }
        match &self.status {
            None => true,
            Some(status) => {
                self.stale
                    || status.session.state == State::Working
                    || status.background.iter().any(|j| j.end.is_none())
            }
        }
    }

    /// Whether to ask for the range shown: it has no answer and none is on
    /// its way.
    pub fn global_due(&self) -> bool {
        self.tab == Tab::Global
            && !self.global.contains_key(&self.range)
            && !self.global_asking.contains(&self.range)
    }

    /// The running background command the digit `n` stands for: id and
    /// command, numbered as the Background section numbers them.
    pub fn running(&self, n: usize) -> Option<(String, String)> {
        let status = self.status.as_ref()?;
        status
            .background
            .iter()
            .filter(|j| j.end.is_none())
            .nth(n.checked_sub(1)?)
            .map(|j| (j.id.clone(), j.command.clone()))
    }

    /// The id of the session shown, once known.
    pub fn id(&self) -> Option<u64> {
        self.status.as_ref().map(|s| s.session.id)
    }

    pub fn scroll(&mut self, by: isize) {
        self.top = self.top.saturating_add_signed(by).min(self.max_top);
    }

    /// Shows the next tab (`forward`) or the one before, round the end, at
    /// the line it was left at.
    pub fn switch(&mut self, forward: bool) {
        let at = self.tab.index();
        let step = if forward { 1 } else { Tab::ALL.len() - 1 };
        let next = (at + step) % Tab::ALL.len();
        let tab = Tab::ALL.get(next).copied().unwrap_or(Tab::Session);
        if let Some(top) = self.tops.get_mut(self.tab.index()) {
            *top = self.top;
        }
        self.tab = tab;
        self.top = self.tops.get(tab.index()).copied().unwrap_or(0);
    }

    /// Shows `range` on the Global tab, from its first line.
    pub fn set_range(&mut self, range: Range) {
        if range != self.range {
            self.range = range;
            self.top = 0;
            self.global_error = None;
        }
    }
}
