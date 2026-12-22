use factory_core::{Flow, FlowNode, Position};
use std::collections::{HashMap, HashSet};

pub(super) const WIDTH: f32 = 216.;
pub(super) const HEIGHT: f32 = 152.;

fn legacy(nodes: &[FlowNode]) -> bool {
    nodes
        .iter()
        .enumerate()
        .all(|(i, n)| n.position.x == 80. + i as f64 * 280. && n.position.y == 180.)
}

// Longest path sets each column. Preserve workflow order for parallel siblings.
fn positions(nodes: &[FlowNode]) -> Result<Vec<Position>, &'static str> {
    let ids: HashSet<_> = nodes.iter().map(|n| n.id.as_str()).collect();
    if ids.len() != nodes.len() {
        return Err("Node identifiers must be unique.");
    }
    let mut depth = HashMap::new();
    let mut counts = vec![0; nodes.len()];
    while depth.len() < nodes.len() {
        let before = depth.len();
        for n in nodes {
            if depth.contains_key(n.id.as_str()) {
                continue;
            }
            if n.depends_on.iter().any(|id| !ids.contains(id.as_str())) {
                return Err("A connection endpoint does not exist.");
            }
            if n.depends_on
                .iter()
                .all(|id| depth.contains_key(id.as_str()))
            {
                let col: usize = n
                    .depends_on
                    .iter()
                    .map(|id| depth[id.as_str()] + 1)
                    .max()
                    .unwrap_or(0);
                counts[col] += 1;
                depth.insert(n.id.as_str(), col);
            }
        }
        if before == depth.len() {
            return Err("Connections form a cycle.");
        }
    }
    let rows = counts.iter().copied().max().unwrap_or_default();
    let mut next = vec![0; nodes.len()];
    Ok(nodes
        .iter()
        .map(|n| {
            let col = depth[n.id.as_str()];
            let row = f64::from(rows - counts[col]) / 2. + f64::from(next[col]);
            next[col] += 1;
            Position {
                x: 80. + col as f64 * 280.,
                y: 80. + row * 216.,
            }
        })
        .collect())
}

pub(super) fn display(flow: &mut Flow) {
    if legacy(&flow.nodes) {
        let _ = arrange(flow);
    }
}

pub(super) fn arrange(flow: &mut Flow) -> Result<(), &'static str> {
    let positions = positions(&flow.nodes)?;
    for (n, p) in flow.nodes.iter_mut().zip(positions) {
        n.position = p;
    }
    Ok(())
}

pub(super) fn automatic(flow: &Flow) -> bool {
    legacy(&flow.nodes)
        || positions(&flow.nodes).is_ok_and(|coords| {
            flow.nodes
                .iter()
                .zip(coords)
                .all(|(n, p)| n.position.x == p.x && n.position.y == p.y)
        })
}

pub(super) fn connect(flow: &mut Flow, source: usize, target: usize) -> Result<(), &'static str> {
    let id = flow.nodes.get(source).ok_or("Missing source.")?.id.clone();
    let deps = &mut flow
        .nodes
        .get_mut(target)
        .ok_or("Missing target.")?
        .depends_on;
    if deps.contains(&id) {
        return Err("Steps are already connected.");
    }
    deps.push(id);
    if let Err(message) = positions(&flow.nodes) {
        flow.nodes[target].depends_on.pop();
        return Err(message);
    }
    Ok(())
}

pub(super) fn remove(flow: &mut Flow, index: usize) {
    let node = flow.nodes.remove(index);
    for other in &mut flow.nodes {
        other.depends_on.retain(|d| d != &node.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fork() -> Flow {
        let nodes: Vec<_> = ["builder","code","tests","architecture","publish"].into_iter().enumerate().map(|(i,id)| {
            let deps = match i {0=>vec![], 4=>vec!["code","tests","architecture"],_=>vec!["builder"]};
            json!({"id":id,"name":id,"agent":"codex","access":"read","prompt":"Review","depends_on":deps,"position":{"x":80+i*280,"y":180}})
        }).collect();
        serde_json::from_value(
            json!({"name":"Issue","id":"new_issue","enabled":true,"nodes":nodes}),
        )
        .unwrap()
    }
    #[test]
    fn fork_and_join_use_separate_rows_and_centered_endpoints() {
        let mut f = fork();
        assert!(automatic(&f));
        display(&mut f);
        assert!(automatic(&f));
        assert_eq!(
            f.nodes
                .iter()
                .map(|n| (n.position.x, n.position.y))
                .collect::<Vec<_>>(),
            [
                (80., 296.),
                (360., 80.),
                (360., 296.),
                (360., 512.),
                (640., 296.)
            ]
        );
        assert_eq!(f.nodes[4].depends_on.len(), 3);
    }

    #[test]
    fn manual_layout_survives_reload_until_arrange() {
        let mut f = fork();
        f.nodes[0].position.x = 321.;
        assert!(!automatic(&f));
        let mut loaded: Flow = serde_json::from_value(serde_json::to_value(f).unwrap()).unwrap();
        display(&mut loaded);
        assert_eq!(loaded.nodes[0].position.x, 321.);
        arrange(&mut loaded).unwrap();
        assert_eq!(loaded.nodes[0].position.x, 80.);
    }

    #[test]
    fn invalid_connection_is_atomic_and_removing_a_step_prunes_edges() {
        let mut f = fork();
        assert!(connect(&mut f, 4, 0).unwrap_err().contains("cycle"));
        assert!(connect(&mut f, 0, 1).is_err());
        assert!(connect(&mut f, 0, 0).is_err());
        assert!(f.nodes[0].depends_on.is_empty());
        remove(&mut f, 0);
        assert!(f.nodes[..3].iter().all(|n| n.depends_on.is_empty()));
        connect(&mut f, 0, 2).unwrap();
        assert_eq!(f.nodes[2].depends_on, ["code"]);
    }
}
