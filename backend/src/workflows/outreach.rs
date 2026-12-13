use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::Workflow;
use super::graph::{Action, Edge, Graph, Node};
use crate::error::{AppError, AppResult};

/// Recover a paused, editable graph from the archived steps. The historical contacts and results stay
/// attached to the original campaign. An import never enrolls contacts or creates delivery jobs.
pub async fn import(db: &PgPool, org: Uuid, segment: Uuid) -> AppResult<Workflow> {
    let existing = super::load(db, org, segment).await?;
    let history: Value = sqlx::query_scalar(
        "select history from outreach_campaign_history where segment_id=$1"
    ).bind(segment).fetch_optional(db).await?.ok_or(AppError::NotFound)?;
    if let Some(workflow) = existing {
        return Ok(workflow);
    }

    let graph = graph_from_history(&history)?;
    let added = sqlx::query_as(
        "insert into campaign_workflows(segment_id,graph) values($1,$2)
         on conflict(segment_id) do nothing returning *"
    ).bind(segment).bind(json!(graph)).fetch_optional(db).await?;
    match added {
        Some(workflow) => Ok(workflow),
        None => super::load(db, org, segment).await?.ok_or(AppError::NotFound),
    }
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().trim().to_owned()
}

fn graph_from_history(history: &Value) -> AppResult<Graph> {
    let mut phases = history["phases"].as_array().filter(|phases| !phases.is_empty() && phases.len()<100)
        .ok_or_else(|| AppError::BadRequest("The archive needs between 1 and 99 campaign steps.".into()))?
        .iter().collect::<Vec<_>>();
    let offset = |phase: &Value| phase["dayOffset"].as_i64().unwrap_or(0);
    phases.sort_by_key(|phase| (offset(phase), phase["stepOrder"].as_i64().unwrap_or(0)));
    let adjust = i64::from(offset(phases[0]) <= 0);
    let mut nodes = Vec::with_capacity(phases.len()+1);
    let mut has_email_thread = false;
    for (index, phase) in phases.into_iter().enumerate() {
        let variant = match phase["winnerVariant"].as_str() {
            Some("B") if phase["variantB"].is_object() => &phase["variantB"],
            _ => &phase["variantA"],
        };
        let subject = text(variant, "subjectOrHook").replace(['\r','\n'], " ");
        let script = text(variant, "bodyOrScript");
        let instructions = if script.is_empty() { text(phase, "besprocheneAktion") } else { script.clone() };
        let (title, action) = match phase["channel"].as_str().unwrap_or_default() {
            "email" if !subject.is_empty() && !script.is_empty() && subject.len()<=500 && script.len()<=24000 => {
                let follow_up = has_email_thread;
                has_email_thread = true;
                ("E-Mail", Action::Email { subject, body:script, follow_up, reviewer_id:None })
            }
            "email" => ("E-Mail prüfen", Action::Manual { body:instructions }),
            "linkedin" => ("LinkedIn prüfen", Action::LinkedinMessage { body:instructions }),
            "call" => ("Anruf", Action::Call { body:instructions }),
            _ => ("Manuelle Aufgabe", Action::Manual { body:instructions }),
        };
        nodes.push(Node {
            id:format!("outreach-{}",index+1),title:title.into(),
            day:offset(phase).saturating_add(adjust).clamp(1,365) as u16,
            x:24+((index%3) as i32)*240,y:24+((index/3) as i32)*144,action,
        });
    }
    let index = nodes.len();
    nodes.push(Node { id:"outreach-end".into(),title:"Kampagne beenden".into(),
        day:nodes.last().unwrap().day,x:24+((index%3) as i32)*240,y:24+((index/3) as i32)*144,action:Action::End });
    let edges = nodes.windows(2).map(|pair| Edge { from:pair[0].id.clone(),to:pair[1].id.clone(),when:None }).collect();
    let graph = Graph { start:nodes[0].id.clone(),nodes,edges };
    graph.validate()?;
    Ok(graph)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_conversion_preserves_day_gaps_and_threads() {
        let graph = graph_from_history(&json!({"phases":[
            {"channel":"email","dayOffset":7,"variantA":{"subjectOrHook":"Follow-up","bodyOrScript":"Any thoughts?"}},
            {"channel":"email","dayOffset":0,"variantA":{"subjectOrHook":"First","bodyOrScript":"Hello!"}},
            {"channel":"call","dayOffset":4,"variantA":{"bodyOrScript":"Ask for feedback."}},
        ]})).unwrap();
        assert_eq!(graph.nodes.iter().map(|n| n.day).collect::<Vec<_>>(),[1,5,8,8]);
        assert!(matches!(graph.nodes[0].action,Action::Email { follow_up:false,.. }));
        assert!(matches!(graph.nodes[1].action,Action::Call { .. }));
        assert!(matches!(graph.nodes[2].action,Action::Email { follow_up:true,.. }));
        assert_eq!(graph.next("outreach-3",None).unwrap().id,"outreach-end");
    }
}
