//! Syllabus topic DAG acyclicity and weight validation.

use anyhow::{Context, Result, bail};
use gate_domain::SyllabusFile;
use petgraph::algo::toposort;
use petgraph::graph::DiGraph;
use std::collections::HashMap;

pub(crate) fn validate_syllabus_dag(syllabus: &SyllabusFile) -> Result<(usize, f64)> {
    let mut graph = DiGraph::<String, ()>::new();
    let mut idx = HashMap::new();
    let mut active_weight = 0.0;

    for t in &syllabus.topics {
        if idx.contains_key(&t.id) {
            bail!("duplicate syllabus topic id: {}", t.id);
        }
        let node = graph.add_node(t.id.clone());
        idx.insert(t.id.clone(), node);
        if !t.weight.is_finite() || t.weight < 0.0 {
            bail!("topic {} has invalid weight {}", t.id, t.weight);
        }
        if t.deprecated_2027 && t.weight != 0.0 {
            bail!(
                "deprecated topic {} must have weight 0.0, got {}",
                t.id,
                t.weight
            );
        }
        if !t.deprecated_2027 {
            active_weight += t.weight;
        }
    }
    for t in &syllabus.topics {
        let to = idx[&t.id];
        for p in &t.prereqs {
            let from = *idx
                .get(p)
                .with_context(|| format!("topic {} has unknown prereq {}", t.id, p))?;
            graph.add_edge(from, to, ());
        }
    }
    if let Err(cycle) = toposort(&graph, None) {
        bail!("syllabus DAG cycle near {}", graph[cycle.node_id()]);
    }
    if !active_weight.is_finite() || (active_weight - 100.0).abs() > 1.0 {
        bail!("active syllabus weights sum to {active_weight:.2}, expected 100.0");
    }
    Ok((syllabus.topics.len(), active_weight))
}
