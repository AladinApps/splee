use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Positive,
    Negative,
    OutOfOffice,
    NoReply,
    NeedsReview,
}

impl Reply {
    pub fn classify(classification: &str) -> Option<Self> {
        match classification {
            "hot" | "meeting_booked" | "positive" | "interested" => Some(Self::Positive),
            "not_interested" | "unsubscribe" | "bounce" | "negative" => Some(Self::Negative),
            "ooo" | "out_of_office" => Some(Self::OutOfOffice),
            "no_reply" => Some(Self::NoReply),
            "question" | "other" | "needs_review" => Some(Self::NeedsReview),
            _ => None,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Positive => "positive",
            Self::Negative => "negative",
            Self::OutOfOffice => "out_of_office",
            Self::NoReply => "no_reply",
            Self::NeedsReview => "needs_review",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Email { subject: String, body: String, #[serde(default)] follow_up: bool, reviewer_id: Option<Uuid> },
    LinkedinConnect { #[serde(default)] body: String },
    LinkedinMessage { body: String },
    Call { #[serde(default)] body: String },
    Manual { #[serde(default)] body: String },
    Wait { days: u16 },
    Condition,
    LeadStatus { status: String },
    AddToList { list_id: Uuid },
    Deal { stage_id: Option<Uuid> },
    Webhook,
    End,
}

impl Action {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Email { .. } => "email",
            Self::LinkedinConnect { .. } => "linkedin_connect",
            Self::LinkedinMessage { .. } => "linkedin_message",
            Self::Call { .. } => "call",
            Self::Manual { .. } => "manual",
            Self::Wait { .. } => "wait",
            Self::Condition => "condition",
            Self::LeadStatus { .. } => "lead_status",
            Self::AddToList { .. } => "add_to_list",
            Self::Deal { .. } => "deal",
            Self::Webhook => "webhook",
            Self::End => "end",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub title: String,
    pub day: u16,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub when: Option<Reply>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Graph {
    pub start: String,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::BadRequest(message.into())
}

impl Graph {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn next(&self, id: &str, reply: Option<Reply>) -> Option<&Node> {
        self.edges.iter().find(|edge| edge.from == id && edge.when == reply).and_then(|edge| self.node(&edge.to))
    }

    pub fn next_condition(&self, id: &str) -> Option<&Node> {
        let mut cursor = id;
        // A non-conditional step has at most one continuation in a valid graph.
        for _ in 0..self.nodes.len() {
            let node = self.next(cursor, None)?;
            if matches!(node.action, Action::Condition) {
                return Some(node);
            }
            cursor = &node.id;
        }
        None
    }

    pub fn validate(&self) -> AppResult<()> {
        if self.nodes.is_empty() || self.nodes.len() > 100 || self.edges.len() > 400 {
            return Err(invalid("A workflow needs 1 to 100 steps and at most 400 connections."));
        }
        let mut nodes = HashMap::new();
        for n in &self.nodes {
            if n.id.is_empty() || n.id.len() > 48 || !n.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
                || n.title.trim().is_empty() || n.title.chars().count() > 120 || !(1..=365).contains(&n.day)
                || !(0..=20000).contains(&n.x) || !(0..=20000).contains(&n.y)
            {
                return Err(invalid("Each step needs a valid ID, title, day and position."));
            }
            if nodes.insert(n.id.as_str(), n).is_some() {
                return Err(invalid("Step IDs must be unique."));
            }
            match &n.action {
                Action::Email { subject, body, .. } if subject.trim().is_empty() || subject.contains(['\n','\r'])
                    || subject.len() > 500 || body.trim().is_empty() || body.len() > 24000 =>
                        return Err(invalid("Add a subject and body to the email step.")),
                Action::Wait { days } if !(1..=365).contains(days) =>
                    return Err(invalid("Wait between 1 and 365 days.")),
                Action::LeadStatus { status } => _ = crate::routes::util_input::one_of("status", status, crate::routes::util_input::LEAD_STATUSES)?,
                Action::Manual { body } | Action::Call { body } | Action::LinkedinConnect { body } | Action::LinkedinMessage { body }
                    if body.len() > 8000 => return Err(invalid("Task instructions must be under 8000 bytes.")),
                _ => {}
            }
        }
        if !nodes.contains_key(self.start.as_str()) {
            return Err(invalid("Select the first step."));
        }

        let mut branches = HashSet::new();
        for edge in &self.edges {
            let from = nodes.get(edge.from.as_str()).ok_or_else(|| invalid("A connection starts at a missing step."))?;
            let to = nodes.get(edge.to.as_str()).ok_or_else(|| invalid("A connection ends at a missing step."))?;
            if !branches.insert((edge.from.as_str(), edge.when)) || matches!(from.action, Action::End)
                || edge.when == Some(Reply::NeedsReview) || (edge.when.is_some() != matches!(from.action, Action::Condition)) || to.day < from.day
            {
                return Err(invalid("Connect each output once and keep steps in chronological order."));
            }
        }
        for node in &self.nodes {
            let outputs = self.edges.iter().filter(|edge| edge.from == node.id).count();
            let expected = match node.action { Action::End => 0, Action::Condition => 4, _ => 1 };
            if outputs != expected {
                return Err(invalid(format!("Connect every output of ‘{}’.", node.title)));
            }
        }

        fn visit<'a>(g: &'a Graph, id: &'a str, active: &mut HashSet<&'a str>, done: &mut HashSet<&'a str>) -> AppResult<()> {
            if done.contains(id) { return Ok(()); }
            if !active.insert(id) { return Err(invalid("A workflow cannot loop back to an earlier step.")); }
            for edge in g.edges.iter().filter(|e| e.from == id) { visit(g, &edge.to, active, done)?; }
            active.remove(id);
            done.insert(id);
            Ok(())
        }
        let mut done = HashSet::new();
        visit(self, &self.start, &mut HashSet::new(), &mut done)?;
        if done.len() != nodes.len() {
            return Err(invalid("Every step must be reachable from the first step."));
        }
        Ok(())
    }
}

pub const EXAMPLE_NAME: &str = "Multichannel · 14 Tage";
pub const EXAMPLE: &str = include_str!("example.json");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_is_reachable_and_branches_on_every_result() {
        let graph: Graph = serde_json::from_str(EXAMPLE).unwrap();
        graph.validate().unwrap();
        let routes = [
            (Reply::Positive, "opportunity"), (Reply::Negative, "negative"),
            (Reply::OutOfOffice, "retry"), (Reply::NoReply, "follow-up"),
        ];
        for (reply, step) in routes {
            assert_eq!(graph.next("reply", Some(reply)).unwrap().id, step);
        }
        assert_eq!(graph.node("first-email").unwrap().day, 1);
        assert_eq!(graph.node("connect").unwrap().day, 3);
        assert_eq!(graph.node("reply").unwrap().day, 6);
        assert_eq!(graph.node("follow-up").unwrap().day, 7);
        assert_eq!(graph.node("call").unwrap().day, 10);
        assert_eq!(graph.node("review").unwrap().day, 14);
    }

    #[test]
    fn rejects_missing_duplicate_and_cyclic_outputs() {
        let graph: Graph = serde_json::from_str(EXAMPLE).unwrap();
        let mut missing = graph.clone();
        missing.edges.retain(|e| e.when != Some(Reply::NoReply));
        assert!(missing.validate().is_err());
        let mut duplicate = graph.clone();
        duplicate.edges.push(duplicate.edges[0].clone());
        assert!(duplicate.validate().is_err());
        let mut looped = graph;
        looped.nodes.iter_mut().filter(|n| n.id == "follow-up").for_each(|n| n.day = 6);
        let edge = looped.edges.iter_mut().find(|e| e.from == "retry").unwrap();
        edge.to = "reply".into();
        assert!(looped.validate().is_err());
    }
}
