//! Automatic placement: signal flows left to right, cables short, few
//! crossings (layered graph drawing).

use std::collections::HashMap;

use crate::Prim;
use crate::graph::{Node, NodeId, NodeKind, Patch};

/// Space between columns and between boxes in a column.
const GAP: [f32; 2] = [72.0, 22.0];

/// Position (top left) for every node. `size` gives a node's box, or `None`
/// if the editor draws it as part of another node; `port_y` the height of an
/// input (`true`) or output port within the box.
pub fn layout(
    p: &Patch,
    size: &dyn Fn(&Node) -> Option<[f32; 2]>,
    port_y: &dyn Fn(&Node, usize, bool) -> f32,
) -> HashMap<NodeId, [f32; 2]> {
    layout_spaced(p, size, port_y, GAP[0], &|_| GAP[1])
}

/// Like [`layout`], with your own space between columns, and below each box.
pub fn layout_spaced(
    p: &Patch,
    size: &dyn Fn(&Node) -> Option<[f32; 2]>,
    port_y: &dyn Fn(&Node, usize, bool) -> f32,
    column_gap: f32,
    gap: &dyn Fn(&Node) -> f32,
) -> HashMap<NodeId, [f32; 2]> {
    let nodes: Vec<&Node> = p.nodes.iter().filter(|n| size(n).is_some()).collect();
    let boxes: Vec<[f32; 2]> = nodes.iter().filter_map(|n| size(n)).collect();
    let index: HashMap<NodeId, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    // (from, from y, to, to y)
    let wires: Vec<(usize, f32, usize, f32)> = p
        .edges
        .iter()
        .filter_map(|e| {
            let (a, b) = (*index.get(&e.from.node)?, *index.get(&e.to.node)?);
            Some((a, port_y(nodes[a], e.from.port, false), b, port_y(nodes[b], e.to.port, true)))
        })
        .collect();
    // Heights include the space below.
    let boxes: Vec<[f32; 2]> = boxes.iter().zip(&nodes).map(|(b, n)| [b[0], b[1] + gap(n)]).collect();
    let n = nodes.len();
    let forward = forward_edges(n, &nodes, &wires);
    let column = columns(n, &nodes, &forward);
    let count = column.iter().max().map_or(0, |m| m + 1);
    let mut cols: Vec<Vec<usize>> = vec![Vec::new(); count];
    for i in 0..n {
        cols[column[i]].push(i);
    }

    // Start with declaration order, then sweep: every box wants to be level
    // with the ports it is wired to.
    let mut y = vec![0.0f32; n];
    for c in &cols {
        stack(c, &boxes, &mut y);
    }
    for sweep in 0..24 {
        let rightwards = sweep % 2 == 0;
        let order: Vec<usize> = if rightwards { (0..count).collect() } else { (0..count).rev().collect() };
        for c in order {
            let mut want: Vec<(f32, usize)> = cols[c]
                .iter()
                .map(|&i| {
                    let mut pull: Vec<f32> = wires
                        .iter()
                        .filter_map(|&(a, ay, b, by)| {
                            if b == i && a != i && (rightwards || sweep > 16) {
                                Some(y[a] + ay - by)
                            } else if a == i && b != i && (!rightwards || sweep > 16) {
                                Some(y[b] + by - ay)
                            } else {
                                None
                            }
                        })
                        .collect();
                    (median(&mut pull).unwrap_or(y[i]), i)
                })
                .collect();
            want.sort_by(|a, b| a.0.total_cmp(&b.0));
            cols[c] = want.iter().map(|w| w.1).collect();
            settle(&want, &boxes, &mut y);
        }
    }

    let mut out = HashMap::new();
    let mut x = 0.0;
    for c in &cols {
        let w = c.iter().map(|&i| boxes[i][0]).fold(0.0, f32::max);
        for &i in c {
            out.insert(nodes[i].id, [x + (w - boxes[i][0]) * 0.5, y[i]]);
        }
        x += w + column_gap;
    }
    let top = out.values().map(|p| p[1]).fold(f32::MAX, f32::min);
    for p in out.values_mut() {
        *p = [p[0].round(), (p[1] - top).round()];
    }
    out
}

/// Drop edges that close loops: what enters a unit delay, then whatever a
/// depth-first walk finds going back.
fn forward_edges(n: usize, nodes: &[&Node], wires: &[(usize, f32, usize, f32)]) -> Vec<(usize, usize)> {
    let mut next = vec![Vec::new(); n];
    for &(a, _, b, _) in wires {
        if !matches!(nodes[b].kind, NodeKind::Prim(Prim::Delay1)) && a != b {
            next[a].push(b);
        }
    }
    let mut state = vec![0u8; n];
    let mut keep = Vec::new();
    let starts: Vec<usize> = (0..n).filter(|i| !next.iter().any(|v| v.contains(i))).chain(0..n).collect();
    for s in starts {
        if state[s] != 0 {
            continue;
        }
        let mut stack = vec![(s, 0)];
        state[s] = 1;
        while let Some((i, k)) = stack.pop() {
            if let Some(&j) = next[i].get(k) {
                stack.push((i, k + 1));
                if state[j] != 1 {
                    keep.push((i, j));
                }
                if state[j] == 0 {
                    state[j] = 1;
                    stack.push((j, 0));
                }
            } else {
                state[i] = 2;
            }
        }
    }
    keep
}

/// Longest distance to the right end, so sources sit next to what they
/// feed; inputs are pinned to the first column and outputs to the last.
fn columns(n: usize, nodes: &[&Node], edges: &[(usize, usize)]) -> Vec<usize> {
    let mut depth = vec![0usize; n];
    for _ in 0..n {
        let mut changed = false;
        for &(a, b) in edges {
            if depth[a] < depth[b] + 1 {
                depth[a] = depth[b] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let has_out = nodes.iter().any(|k| matches!(k.kind, NodeKind::Output(_)));
    for i in 0..n {
        // Dead ends that aren't outputs shouldn't share the outputs' column.
        if has_out && !matches!(nodes[i].kind, NodeKind::Output(_)) {
            depth[i] = depth[i].max(1);
        }
    }
    let max = depth.iter().copied().max().unwrap_or(0);
    (0..n).map(|i| if matches!(nodes[i].kind, NodeKind::Input(_)) { 0 } else { max - depth[i] }).collect()
}

fn median(v: &mut [f32]) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    match v.len() {
        0 => None,
        n if n % 2 == 1 => Some(v[n / 2]),
        n => Some((v[n / 2 - 1] + v[n / 2]) * 0.5),
    }
}

fn stack(col: &[usize], boxes: &[[f32; 2]], y: &mut [f32]) {
    let total: f32 = col.iter().map(|&i| boxes[i][1]).sum();
    let mut at = -total * 0.5;
    for &i in col {
        y[i] = at;
        at += boxes[i][1];
    }
}

/// Place boxes as close to their wishes as possible without overlap, by
/// merging touching boxes into blocks that share their mean displacement.
fn settle(want: &[(f32, usize)], boxes: &[[f32; 2]], y: &mut [f32]) {
    // (sum of (wish − offset in block), members, height, start)
    let mut blocks: Vec<(f32, Vec<usize>, f32)> = Vec::new();
    for &(w, i) in want {
        blocks.push((w, vec![i], boxes[i][1]));
        while blocks.len() > 1 {
            let k = blocks.len();
            let start = |b: &(f32, Vec<usize>, f32)| b.0 / b.1.len() as f32;
            if start(&blocks[k - 2]) + blocks[k - 2].2 <= start(&blocks[k - 1]) {
                break;
            }
            let Some(b) = blocks.pop() else { break };
            let a = &mut blocks[k - 2];
            a.0 += b.0 - b.1.len() as f32 * a.2;
            a.1.extend(b.1);
            a.2 += b.2;
        }
    }
    for (sum, members, _) in blocks {
        let mut at = sum / members.len() as f32;
        for i in members {
            y[i] = at;
            at += boxes[i][1];
        }
    }
}
