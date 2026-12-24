//! What programs in a terminal report about themselves (Program Status Protocol, OSC 7501),
//! and the terminal events that arrive as `block_event`s on the control connection.
use super::data::TERMINAL_CREATOR;
use serde_json::Value;
use std::collections::BTreeMap;

/// A record's state. Ordered by urgency: a tab shows its most urgent record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProgramState {
    #[default]
    Idle,
    Done,
    Working,
    Error,
    Blocked,
}

impl ProgramState {
    /// Unknown states read as idle, so a newer server's states never raise an alarm.
    pub fn parse(value: &str) -> Self {
        match value {
            "working" => Self::Working,
            "done" => Self::Done,
            "blocked" => Self::Blocked,
            "error" => Self::Error,
            _ => Self::Idle,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Done => "Done",
            Self::Working => "Working",
            Self::Error => "Error",
            Self::Blocked => "Needs attention",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockedKind {
    Permission,
    Question,
    Auth,
}

impl BlockedKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Permission => "Needs approval",
            Self::Question => "Question",
            Self::Auth => "Needs sign-in",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatusRecord {
    pub state: ProgramState,
    pub kind: Option<BlockedKind>,
    pub progress: Option<u8>,
    /// The program that reported, as `effective_app` (or `app`) names it.
    pub app: Option<String>,
    /// The program's own words; shown only as plain text.
    pub title: Option<String>,
    pub msg: Option<String>,
    pub updated_at: Option<String>,
    /// The program reported idle right after working, which reads here as done.
    pub inferred_done: bool,
}

impl StatusRecord {
    pub fn parse(value: &Value) -> Self {
        let text = |key: &str| {
            value[key]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        Self {
            state: ProgramState::parse(value["state"].as_str().unwrap_or_default()),
            kind: match value["kind"].as_str() {
                Some("permission") => Some(BlockedKind::Permission),
                Some("question") => Some(BlockedKind::Question),
                Some("auth") => Some(BlockedKind::Auth),
                _ => None,
            },
            progress: value["progress"].as_u64().map(|p| p.min(100) as u8),
            app: text("effective_app").or_else(|| text("app")),
            title: text("title"),
            msg: text("msg"),
            updated_at: text("updated_at"),
            inferred_done: false,
        }
    }

    fn repeats(&self, other: &Self) -> bool {
        self.state == other.state
            && self.kind == other.kind
            && self.progress == other.progress
            && self.app == other.app
            && self.title == other.title
            && self.msg == other.msg
    }

    /// The word a tab shows for this record.
    pub fn badge(&self) -> &'static str {
        match (self.state, self.kind) {
            (ProgramState::Blocked, Some(kind)) => kind.label(),
            (ProgramState::Blocked, None) => "Needs input",
            (state, _) => state.name(),
        }
    }
}

/// The id of the record a program keeps for itself, rather than for one of its tasks.
const ROOT: &str = "";

/// Store a live report. Some programs, such as OpenCode, go from working straight to idle
/// without ever reporting done, so that counts as finishing. Only the root record does:
/// a task going idle doesn't mean its program is finished.
pub fn apply_report(
    records: &mut BTreeMap<String, StatusRecord>,
    id: String,
    mut record: StatusRecord,
) {
    if id == ROOT
        && record.state == ProgramState::Idle
        && let Some(previous) = records.get(ROOT)
        && (previous.state == ProgramState::Working || previous.inferred_done)
    {
        record.state = ProgramState::Done;
        record.inferred_done = true;
        record.title = record.title.or_else(|| previous.title.clone());
    }
    records.insert(id, record);
}

/// Forget what was reported before a reconnect, except a finish only this client knows of.
pub fn forget_reports(records: &mut BTreeMap<String, StatusRecord>) {
    records.retain(|_, record| record.inferred_done);
}

/// Replace a block's records with a `program_status` reply, keeping an inferred finish while
/// the server still holds the report it came from.
pub fn reload_reports(records: &mut BTreeMap<String, StatusRecord>, reply: &Value) {
    let finished = records.remove(ROOT).filter(|record| record.inferred_done);
    *records = parse_status(reply);
    if let (Some(finished), Some(root)) = (finished, records.get_mut(ROOT))
        && root.state == ProgramState::Idle
        && root.updated_at == finished.updated_at
    {
        *root = finished;
    }
}

/// The records to list, by id. A program with one task may report it twice, for itself and
/// for the task; the root record is left out when it only repeats another.
pub fn listed(
    records: &BTreeMap<String, StatusRecord>,
) -> impl Iterator<Item = (&String, &StatusRecord)> {
    let repeated = records.get(ROOT).is_some_and(|root| {
        records
            .iter()
            .any(|(id, record)| id != ROOT && root.repeats(record))
    });
    records
        .iter()
        .filter(move |(id, _)| !(repeated && id.as_str() == ROOT))
}

/// The most urgent record of a block, which decides its tab indicator.
pub fn summary(records: &BTreeMap<String, StatusRecord>) -> Option<&StatusRecord> {
    records.values().max_by_key(|r| r.state)
}

/// The name to show for a process: the basename of the first of `script`, `argv0` and
/// `name` that is present, without a login shell's leading `-`.
pub fn program_name(process: &Value) -> Option<String> {
    ["script", "argv0", "name"]
        .iter()
        .filter_map(|key| process[*key].as_str())
        .find(|s| !s.is_empty())
        .map(|s| s.rsplit('/').next().unwrap_or(s).trim_start_matches('-'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub name: Option<String>,
    /// Foreground script, invocation, and executable identities reported by the server.
    /// Keep these separate from the display name so launchers can be unwrapped.
    pub identities: Vec<String>,
    pub cwd: Option<String>,
    /// The foreground process and its ancestors.
    pub pids: Vec<u64>,
}

impl Process {
    pub fn parse(payload: &Value) -> Self {
        let foreground = &payload["foreground"];
        let ancestors = || payload["ancestors"].as_array().into_iter().flatten();
        let mut pids: Vec<u64> = foreground["pid"].as_u64().into_iter().collect();
        pids.extend(ancestors().filter_map(|a| a["pid"].as_u64()));
        let name = program_name(foreground);
        // Git can make its delta pager the foreground process. Standalone tools
        // named delta (including DeltaDB) still keep their own identity.
        let git_pager = name.as_deref() == Some("delta")
            && ancestors().any(|a| program_name(a).as_deref() == Some("git"));
        let identities = if git_pager {
            vec!["git".into()]
        } else {
            ["script", "path", "invoked_path", "argv0", "name"]
                .into_iter()
                .filter_map(|key| foreground[key].as_str().filter(|value| !value.is_empty()))
                .map(str::to_owned)
                .collect()
        };
        Self {
            name: if git_pager { Some("git".into()) } else { name },
            identities,
            cwd: foreground["cwd"].as_str().map(str::to_owned),
            pids,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BlockEvent {
    StatusChanged {
        id: String,
        record: StatusRecord,
    },
    StatusRemoved {
        ids: Vec<String>,
    },
    Process(Process),
    /// A program set the title (empty: cleared), with the pid that set it.
    Title {
        text: String,
        owner: Option<u64>,
    },
    Pwd(String),
    Notification {
        title: String,
        body: String,
    },
    Progress {
        state: String,
        progress: Option<u8>,
    },
    Bell,
    Exited {
        code: i64,
    },
}

/// A terminal `block_event`'s block and meaning; none for other creators and events.
pub fn parse_block_event(payload: &Value) -> Option<(String, BlockEvent)> {
    if payload["creator_name"] != TERMINAL_CREATOR {
        return None;
    }
    let block = payload["block_id"].as_str()?.to_owned();
    let inner = &payload["payload"];
    let event = match payload["name"].as_str()? {
        "program_status_changed" => BlockEvent::StatusChanged {
            id: inner["id"].as_str().unwrap_or_default().to_owned(),
            record: StatusRecord::parse(&inner["record"]),
        },
        "program_status_removed" => BlockEvent::StatusRemoved {
            ids: inner["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|id| id.as_str().unwrap_or_default().to_owned())
                .collect(),
        },
        "process_changed" => BlockEvent::Process(Process::parse(inner)),
        "title_changed" => BlockEvent::Title {
            text: inner["title"].as_str().unwrap_or_default().to_owned(),
            owner: inner["owner"]["pid"].as_u64(),
        },
        "pwd_changed" => BlockEvent::Pwd(pwd_path(inner["pwd"].as_str().unwrap_or_default())),
        "desktop_notification" => BlockEvent::Notification {
            title: inner["title"].as_str().unwrap_or_default().to_owned(),
            body: inner["body"].as_str().unwrap_or_default().to_owned(),
        },
        "progress_report" => BlockEvent::Progress {
            state: inner["state"].as_str().unwrap_or_default().to_owned(),
            progress: inner["progress"].as_u64().map(|p| p.min(100) as u8),
        },
        "bell" => BlockEvent::Bell,
        "child_exited" => BlockEvent::Exited {
            code: inner["exit_code"].as_i64().unwrap_or(0),
        },
        _ => return None,
    };
    Some((block, event))
}

/// `program_status` replies: every record by id (the root record has an empty id).
pub fn parse_status(reply: &Value) -> BTreeMap<String, StatusRecord> {
    reply["records"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|record| {
            (
                record["id"].as_str().unwrap_or_default().to_owned(),
                StatusRecord::parse(record),
            )
        })
        .collect()
}

/// OSC 7 reports `file://host/path`; the path is what's useful to show.
pub fn pwd_path(value: &str) -> String {
    let Some(rest) = value.strip_prefix("file://") else {
        return value.to_owned();
    };
    let path = rest.find('/').map_or("/", |i| &rest[i..]);
    percent_decode(path)
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&value[i + 1..i + 3], 16)
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(name: &str, payload: Value) -> Value {
        json!({"block_id": "b", "creator_name": TERMINAL_CREATOR, "name": name, "payload": payload})
    }

    #[test]
    fn status_records_parse_and_rank() {
        let (block, parsed) = parse_block_event(&event(
            "program_status_changed",
            json!({"id": "", "record": {"state": "blocked", "kind": "permission",
                "app": "claude", "msg": "Allow edit?", "updated_at": "2026-11-14T00:00:00Z"}}),
        ))
        .unwrap();
        assert_eq!(block, "b");
        let BlockEvent::StatusChanged { record, .. } = parsed else {
            panic!("status event")
        };
        assert_eq!(record.badge(), "Needs approval");
        assert_eq!(record.app.as_deref(), Some("claude"));

        let mut records = BTreeMap::new();
        records.insert(
            "a".into(),
            StatusRecord::parse(&json!({"state": "working", "progress": 40})),
        );
        records.insert("b".into(), record);
        records.insert(
            "c".into(),
            StatusRecord::parse(&json!({"state": "from-the-future"})),
        );
        assert_eq!(summary(&records).unwrap().state, ProgramState::Blocked);
        assert_eq!(records["a"].progress, Some(40));
        assert_eq!(records["c"].state, ProgramState::Idle);
    }

    #[test]
    fn process_title_and_pwd() {
        let (_, process) = parse_block_event(&event(
            "process_changed",
            json!({"foreground": {"pid": 9, "name": "node", "script": "/usr/lib/claude/cli.js",
                "cwd": "/home/me"}, "ancestors": [{"pid": 3, "argv0": "-zsh"}]}),
        ))
        .unwrap();
        assert_eq!(
            process,
            BlockEvent::Process(Process {
                name: Some("cli.js".into()),
                identities: vec!["/usr/lib/claude/cli.js".into(), "node".into()],
                cwd: Some("/home/me".into()),
                pids: vec![9, 3],
            })
        );
        assert_eq!(
            program_name(&json!({"argv0": "-zsh"})).as_deref(),
            Some("zsh")
        );
        let (_, pwd) = parse_block_event(&event(
            "pwd_changed",
            json!({"pwd": "file://box/home/me/my%20dir"}),
        ))
        .unwrap();
        assert_eq!(pwd, BlockEvent::Pwd("/home/me/my dir".into()));
        assert!(
            parse_block_event(&json!({"creator_name": "other", "block_id": "b", "name": "bell"}))
                .is_none()
        );
    }

    fn record(value: Value) -> StatusRecord {
        StatusRecord::parse(&value)
    }

    #[test]
    fn a_root_record_repeating_its_task_is_listed_once() {
        let working = json!({"state": "working", "app": "opencode", "title": "Fix login"});
        let mut records = BTreeMap::from([
            (String::new(), record(working.clone())),
            ("ses_1".to_owned(), record(working)),
        ]);
        let ids = |records: &BTreeMap<String, StatusRecord>| {
            listed(records)
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&records), ["ses_1"]);

        // A root record with something of its own to say stays.
        records.insert(
            String::new(),
            record(json!({"state": "working", "app": "deploy", "msg": "Deploying"})),
        );
        assert_eq!(ids(&records), ["", "ses_1"]);
        records.remove("ses_1");
        assert_eq!(ids(&records), [""]);
    }

    #[test]
    fn going_idle_after_working_is_done() {
        let mut records = BTreeMap::new();
        let mut report = |id: &str, value: Value| {
            apply_report(&mut records, id.into(), record(value));
            records[id].clone()
        };
        // Idle at the start is only idle.
        assert_eq!(
            report("", json!({"state": "idle"})).state,
            ProgramState::Idle
        );
        report("", json!({"state": "working", "title": "Fix login"}));
        let done = report("", json!({"state": "idle"}));
        assert_eq!(done.state, ProgramState::Done);
        assert_eq!(done.title.as_deref(), Some("Fix login"));
        // Repeating idle doesn't take the finish back; working again does.
        assert_eq!(
            report("", json!({"state": "idle"})).state,
            ProgramState::Done
        );
        assert_eq!(
            report("", json!({"state": "working"})).state,
            ProgramState::Working
        );
        // Neither a reported done, nor a task, turns idle into a finish.
        report("", json!({"state": "done"}));
        assert_eq!(
            report("", json!({"state": "idle"})).state,
            ProgramState::Idle
        );
        report("task", json!({"state": "working"}));
        assert_eq!(
            report("task", json!({"state": "idle"})).state,
            ProgramState::Idle
        );
    }

    #[test]
    fn an_inferred_finish_survives_a_reconnect() {
        let mut records = BTreeMap::new();
        for value in [
            json!({"state": "working", "updated_at": "1"}),
            json!({"state": "idle", "updated_at": "2"}),
        ] {
            apply_report(&mut records, String::new(), record(value));
        }
        let reply = |at: &str| json!({"records": [{"state": "idle", "updated_at": at}]});
        forget_reports(&mut records);
        reload_reports(&mut records, &reply("2"));
        assert_eq!(records[""].state, ProgramState::Done);
        // The program has reported since.
        forget_reports(&mut records);
        reload_reports(&mut records, &reply("3"));
        assert_eq!(records[""].state, ProgramState::Idle);
        forget_reports(&mut records);
        assert!(records.is_empty());
    }

    #[test]
    fn status_query_reply() {
        let records = parse_status(&json!({"records": [
            {"state": "working", "updated_at": "x"},
            {"id": "build/test", "state": "error", "msg": "2 failed", "updated_at": "x"}]}));
        assert_eq!(records.len(), 2);
        assert_eq!(records["build/test"].msg.as_deref(), Some("2 failed"));
        assert_eq!(records[""].state, ProgramState::Working);
    }
}
