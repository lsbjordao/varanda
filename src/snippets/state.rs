use super::extract::{blocks, Block};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_EVENT: usize = 4 << 20;
pub const TTL: u64 = 1800;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Provider {
    Codex,
    Claude,
}
impl Provider {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "codex" => Some(Self::Codex),
            "claude" => Some(Self::Claude),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex CLI",
            Self::Claude => "Claude Code",
        }
    }
}
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub enum Content {
    Message(String),
    Markdown(String),
    Blocks(Vec<Block>),
}
#[derive(Debug, Serialize, Deserialize)]
pub struct State {
    pub provider: Provider,
    pub full: bool,
    pub generation: String,
    pub agent: super::binding::Process,
    pub session: String,
    pub epoch: u64,
    turn: String,
    pending: bool,
    pub revision: u64,
    pub received: u64,
    pub content: Content,
}
fn id(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
    })
}
impl State {
    pub fn new(
        provider: Provider,
        full: bool,
        generation: String,
        agent: super::binding::Process,
    ) -> Self {
        Self {
            provider,
            full,
            generation,
            agent,
            epoch: 0,
            session: String::new(),
            turn: String::new(),
            pending: false,
            revision: 0,
            received: 0,
            content: Content::Message("Waiting for SessionStart. Check hooks or use /copy.".into()),
        }
    }
    pub fn notice(&mut self, message: &str) {
        self.pending = false;
        self.revision += 1;
        self.received = 0;
        self.content = Content::Message(message.into());
    }
    pub fn expired(&self, now: u64) -> bool {
        self.received != 0 && (now < self.received || now - self.received >= TTL)
    }
    pub fn event(&mut self, event: &Value, now: u64) {
        if [
            "agent_id",
            "agent_type",
            "agent_transcript_path",
            "subagent_id",
        ]
        .iter()
        .any(|k| !event[k].is_null())
        {
            return;
        }
        if !matches!(
            event["hook_event_name"].as_str(),
            Some("SessionStart" | "UserPromptSubmit" | "Stop" | "SessionEnd")
        ) {
            return;
        }
        let Some(session) = id(&event["session_id"]) else {
            self.notice("Uncertain source. Try /copy.");
            return;
        };
        let turn = id(&event["turn_id"]);
        match event["hook_event_name"].as_str() {
            Some("SessionStart") => {
                let source = event["source"].as_str();
                if !matches!(source, Some("startup" | "resume" | "clear" | "compact")) {
                    self.session.clear();
                    self.notice("Unknown session. Restart the integration.");
                    return;
                }
                if !self.session.is_empty() && source == Some("startup") {
                    if session != self.session {
                        self.session.clear();
                        self.notice("Ambiguous session. Relaunch the integration.");
                    }
                    return;
                }
                self.session = session.into();
                self.turn.clear();
                self.epoch += 1;
                self.notice("No response yet.");
            }
            Some("UserPromptSubmit" | "Stop" | "SessionEnd") if self.session != session => {
                if event["hook_event_name"] == "UserPromptSubmit" {
                    self.session.clear();
                    self.notice("Session changed. Restart the integration.");
                }
            }
            Some("SessionEnd") => {
                self.session.clear();
                self.notice("Session ended.");
            }
            Some("UserPromptSubmit") => {
                if self.provider == Provider::Codex && turn.is_none() {
                    self.notice("Missing turn ID. Try /copy.");
                    return;
                }
                if turn == Some(self.turn.as_str()) {
                    return;
                }
                self.turn = turn.unwrap_or_default().into();
                self.notice("Response pending…");
                self.pending = true;
            }
            Some("Stop") if self.pending => {
                if !self.turn.is_empty() && turn != Some(&self.turn) {
                    if turn.is_none() {
                        self.notice("Missing turn ID. Try /copy.");
                    }
                    return;
                }
                if event["stop_hook_active"] == true {
                    self.notice("Uncertain final response. Try /copy.");
                    return;
                }
                let Some(text) = event["last_assistant_message"].as_str() else {
                    self.notice("Final response unavailable. Try /copy.");
                    return;
                };
                if text.len() > 2 << 20 {
                    self.notice("Response exceeds 2 MiB.");
                    return;
                }
                self.pending = false;
                self.revision += 1;
                self.received = now;
                self.content = if self.full {
                    Content::Markdown(text.into())
                } else {
                    match blocks(text) {
                        Ok(b) => Content::Blocks(b),
                        Err(_) => Content::Message("Code limit exceeded. Try /copy.".into()),
                    }
                };
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn state(provider: Provider, full: bool) -> State {
        let mut s = State::new(
            provider,
            full,
            "run".into(),
            super::super::binding::Process::current().unwrap(),
        );
        s.event(
            &json!({"session_id":"a","hook_event_name":"SessionStart","source":"startup"}),
            1,
        );
        s
    }
    fn prompt(s: &mut State, turn: &str) {
        s.event(&json!({"session_id":"a","hook_event_name":"UserPromptSubmit","turn_id":turn,"prompt":"never store"}),2);
    }
    #[test]
    fn ordering_and_privacy() {
        let mut s = state(Provider::Codex, false);
        let mut e = json!({"hook_event_name":"Stop","session_id":"a","turn_id":"1","last_assistant_message":"private\n~~~\nx\n~~~"});
        prompt(&mut s, "1");
        s.event(&e, 3);
        let stored = serde_json::to_string(&s).unwrap();
        assert!(!stored.contains("private") && !stored.contains("never store"));
        assert!(matches!(&s.content,Content::Blocks(b) if b[0].body=="x\n"));
        s.event(&e, 4);
        assert_eq!(s.received, 3);
        prompt(&mut s, "2");
        s.event(&e, 5);
        assert!(s.pending);
        e["turn_id"] = json!("2");
        e["agent_id"] = json!("child");
        s.event(&e, 6);
        assert!(s.pending);
        e["agent_id"] = Value::Null;
        e["last_assistant_message"] = Value::Null;
        s.event(&e, 7);
        assert!(!s.pending && s.received == 0);
        prompt(&mut s, "3");
        e["turn_id"] = json!("3");
        e["last_assistant_message"] = json!("plain");
        s.event(&e, 8);
        assert_eq!(s.content, Content::Blocks(vec![]));
    }
    #[test]
    fn full_and_expiry() {
        let mut s = state(Provider::Claude, true);
        let md = include_str!("../../tests/fixtures/response.md");
        prompt(&mut s, "");
        s.event(
            &json!({"session_id":"a","hook_event_name":"Stop","last_assistant_message":md}),
            5,
        );
        assert_eq!(s.content, Content::Markdown(md.into()));
        assert!(s.expired(1805) && !s.expired(1804) && s.expired(3));
        s.event(
            &json!({"session_id":"b","hook_event_name":"SessionStart","source":"resume"}),
            7,
        );
        assert!(matches!(s.content, Content::Message(_)));
    }
}
