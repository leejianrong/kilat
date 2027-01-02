// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The platform accessibility tree (AT-SPI) as a third source for the element list. It gives exact names, roles and
//! state (focused, checked, a field's value, which window is active) that OCR and the detector can only guess at.
//!
//! The catch is where things are. On Wayland the tree reports positions relative to a window, and some toolkits (the
//! LibreOffice toolbars) relative to an inner window that has its own origin. So every tree node is placed by pixel
//! evidence: a node is kept only when, at some offset, it lands on an OCR or detector box of about the same size or with
//! the same text. Nodes nothing on screen confirms are dropped, so a wrong offset costs names, never a wrong click.

use std::collections::{HashMap, HashSet};

use kilat_core::perceive::Element;

/// One accessible object that is on screen. `rect` is relative to its window (or inner window); `screen` is what the
/// toolkit reports as screen coordinates, which Wayland leaves at 0,0.
#[derive(Debug, Clone, Default)]
pub struct AtNode {
    pub role: String,
    pub name: String,
    /// The text of a field or label, when it has any.
    pub value: String,
    /// focused, active, selected, checked, editable, modal, disabled.
    pub states: Vec<String>,
    pub rect: [i32; 4],
    pub screen: [i32; 4],
    /// Index of the top-level window this node sits in (its own index for the window itself).
    pub top: usize,
}

#[derive(Debug, Clone, Default)]
pub struct AtTree {
    pub nodes: Vec<AtNode>,
}

/// Reads the tree of the running desktop.
pub trait TreeSource: Send + Sync {
    fn read(&self) -> Option<AtTree>;
}

const BIN: i32 = 4;
/// A placement needs this many nodes that land on a box.
const MIN_SUPPORT: usize = 3;
const MAX_PEAKS: usize = 6;

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Roles that hold something a person reads or presses, as opposed to layout containers.
fn is_item(role: &str) -> bool {
    !matches!(
        role,
        "panel"
            | "filler"
            | "frame"
            | "dialog"
            | "alert"
            | "window"
            | "root pane"
            | "scroll pane"
            | "viewport"
            | "split pane"
            | "tool bar"
            | "menu bar"
            | "layered pane"
            | "separator"
            | "application"
            | "table"
            | "tree table"
            | "list"
            | "tree"
            | "section"
            | "document frame"
            | "document spreadsheet"
            | "document text"
            | "redundant object"
            | "unknown"
            | "status bar"
            | "glass pane"
            | "option pane"
    )
}

fn role_name(role: &str) -> String {
    match role {
        "push button" => "button",
        "toggle button" => "toggle",
        "check box" | "check menu item" => "checkbox",
        "radio button" | "radio menu item" => "radio",
        "menu item" => "menuitem",
        "label" | "static" | "caption" => "text",
        "text" | "entry" | "password text" | "paragraph" => "textbox",
        "combo box" => "combo",
        "page tab" => "tab",
        "list item" => "item",
        "table cell" => "cell",
        "spin button" => "spin",
        r => return r.replace(' ', "_"),
    }
    .into()
}

fn shifted(r: [i32; 4], (dx, dy): (i32, i32)) -> [i32; 4] {
    [r[0] + dx, r[1] + dy, r[2], r[3]]
}

fn iou(a: [i32; 4], b: [i32; 4]) -> f32 {
    let (x0, y0) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x1, y1) = (
        (a[0] + a[2]).min(b[0] + b[2]),
        (a[1] + a[3]).min(b[1] + b[3]),
    );
    let inter = ((x1 - x0).max(0) as f32) * ((y1 - y0).max(0) as f32);
    let union = (a[2] * a[3]) as f32 + (b[2] * b[3]) as f32 - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

fn to_i32(b: [u32; 4]) -> [i32; 4] {
    b.map(|v| v as i32)
}

fn to_u32(b: [i32; 4]) -> [u32; 4] {
    b.map(|v| v.max(0) as u32)
}

/// Offsets that several (node, box) pairs agree on, strongest first, each with the mean offset of its pairs.
fn peaks(nodes: &[&AtNode], els: &[Element], taken: &[bool]) -> Vec<(i32, i32)> {
    let mut bins: HashMap<(i32, i32), (u32, i64, i64, u32)> = HashMap::new();
    for n in nodes {
        let label = norm(if n.name.is_empty() { &n.value } else { &n.name });
        let c = (n.rect[0] * 2 + n.rect[2], n.rect[1] * 2 + n.rect[3]);
        for (e, _) in els.iter().zip(taken).filter(|(_, t)| !**t) {
            let b = to_i32(e.bounds);
            let weight = if label.len() >= 2
                && (norm(&e.name) == label || (label.len() >= 4 && norm(&e.name).contains(&label)))
            {
                2
            } else if (b[2] - n.rect[2]).abs() <= 6
                && (b[3] - n.rect[3]).abs() <= 6
                && n.rect[2] >= 10
            {
                1
            } else {
                continue;
            };
            let (dx, dy) = ((b[0] * 2 + b[2] - c.0) / 2, (b[1] * 2 + b[3] - c.1) / 2);
            let bin = bins
                .entry((dx.div_euclid(BIN), dy.div_euclid(BIN)))
                .or_default();
            bin.0 += weight;
            bin.1 += dx as i64;
            bin.2 += dy as i64;
            bin.3 += 1;
        }
    }
    let mut list: Vec<_> = bins.into_values().collect();
    list.sort_by_key(|b| std::cmp::Reverse(b.0));
    list.iter()
        .take(40)
        .map(|b| ((b.1 / b.3 as i64) as i32, (b.2 / b.3 as i64) as i32))
        .collect()
}

/// Replaces the OCR and detector elements the tree can confirm with the tree's own (real names, roles and state), adds a
/// `window` element per top-level window, and leaves everything else as it was.
pub fn merge_tree(tree: &AtTree, els: Vec<Element>) -> Vec<Element> {
    let mut taken = vec![false; els.len()];
    let mut out: Vec<Element> = Vec::new();
    let mut windows: Vec<Element> = Vec::new();
    for (fi, f) in tree.nodes.iter().enumerate().filter(|(i, n)| n.top == *i) {
        let cands: Vec<usize> = (0..tree.nodes.len())
            .filter(|&i| tree.nodes[i].top == fi && is_item(&tree.nodes[i].role))
            .filter(|&i| tree.nodes[i].rect[2] > 2 && tree.nodes[i].rect[3] > 2)
            .collect();
        let refs: Vec<&AtNode> = cands.iter().map(|&i| &tree.nodes[i]).collect();
        let popup =
            matches!(f.role.as_str(), "dialog" | "alert") || f.states.iter().any(|s| s == "modal");
        let mut claimed: HashSet<usize> = HashSet::new();
        let mut frame_at: Option<(i32, i32)> = None;
        let mut used = 0;
        for off in peaks(&refs, &els, &taken) {
            if used == MAX_PEAKS {
                break;
            }
            // which nodes land on a box at this offset, each on its best-fitting one
            let mut hits: Vec<(usize, usize)> = Vec::new();
            for &ci in &cands {
                let r = shifted(tree.nodes[ci].rect, off);
                let best = (0..els.len())
                    .filter(|&e| !taken[e])
                    .map(|e| (e, iou(r, to_i32(els[e].bounds))))
                    .filter(|(_, v)| *v >= 0.5)
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((e, _)) = best {
                    hits.push((ci, e));
                }
            }
            let fresh: Vec<_> = hits.iter().filter(|(c, _)| !claimed.contains(c)).collect();
            if hits.len() < MIN_SUPPORT || fresh.len() < 2 || fresh.len() * 10 < hits.len() * 4 {
                continue;
            }
            used += 1;
            frame_at.get_or_insert(off);
            for &&(ci, e) in &fresh {
                if taken[e] {
                    continue; // two nodes on one box: the first wins
                }
                claimed.insert(ci);
                taken[e] = true;
                let n = &tree.nodes[ci];
                let mut state: Vec<String> = n
                    .states
                    .iter()
                    .filter(|s| !matches!(s.as_str(), "active" | "enabled" | "showing"))
                    .cloned()
                    .collect();
                let textual = matches!(
                    role_name(&n.role).as_str(),
                    "textbox" | "combo" | "spin" | "cell"
                );
                if textual && !n.value.is_empty() && !n.name.is_empty() {
                    state.push(format!(
                        "value \"{}\"",
                        n.value.chars().take(60).collect::<String>()
                    ));
                }
                out.push(Element {
                    id: 0,
                    role: role_name(&n.role),
                    name: if n.name.is_empty() {
                        n.value.clone()
                    } else {
                        n.name.clone()
                    },
                    state: state.join(" "),
                    region: if popup {
                        "dialog".into()
                    } else {
                        String::new()
                    },
                    bounds: to_u32(shifted(n.rect, off)),
                });
            }
        }
        if !f.name.is_empty() && f.role != "application" {
            windows.push(Element {
                id: 0,
                role: "window".into(),
                name: f.name.clone(),
                state: if f.states.iter().any(|s| s == "active") {
                    "active".into()
                } else {
                    String::new()
                },
                region: "windows".into(),
                bounds: frame_at.map_or([0; 4], |o| to_u32(shifted(f.rect, o))),
            });
        }
    }
    let mut merged: Vec<Element> = els
        .into_iter()
        .zip(taken)
        .filter(|(_, t)| !t)
        .map(|(e, _)| e)
        .collect();
    merged.extend(out);
    merged.sort_by_key(|e| (e.bounds[1] / 16, e.bounds[0]));
    merged.extend(windows);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{merge::compose, Detection, TextBox};
    use serde_json::Value;

    fn lines(s: &str) -> Vec<Value> {
        s.lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// LibreOffice Calc on GNOME Wayland (tree dumped from the test VM, frame 1280x800): window-relative extents, screen
    /// extents all 0,0, and the toolbars reported relative to inner windows.
    fn calc() -> (AtTree, Vec<Element>) {
        let mut tree = AtTree::default();
        let mut stack: Vec<(i64, usize)> = Vec::new();
        for v in lines(include_str!("../testdata/calc_tree.jsonl")) {
            let depth = v["depth"].as_i64().unwrap();
            while stack.last().is_some_and(|(d, _)| *d >= depth) {
                stack.pop();
            }
            let i = tree.nodes.len();
            let top = if depth <= 1 {
                i
            } else {
                stack[1.min(stack.len() - 1)].1
            };
            let r = |k: &str| -> [i32; 4] {
                v[k].as_array().map_or([0; 4], |a| {
                    std::array::from_fn(|j| a[j].as_i64().unwrap() as i32)
                })
            };
            tree.nodes.push(AtNode {
                role: v["role"].as_str().unwrap().into(),
                name: v["name"].as_str().unwrap().into(),
                value: v["text"].as_str().unwrap_or("").into(),
                states: v["st"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().into())
                    .collect(),
                rect: r("w"),
                screen: r("s"),
                top,
            });
            stack.push((depth, i));
        }
        let texts: Vec<TextBox> = lines(include_str!("../testdata/calc_ocr.jsonl"))
            .iter()
            .map(|v| TextBox {
                text: v["text"].as_str().unwrap().into(),
                score: v["score"].as_f64().unwrap() as f32,
                bounds: std::array::from_fn(|j| v["bounds"][j].as_u64().unwrap() as u32),
            })
            .collect();
        let icons: Vec<Detection> = lines(include_str!("../testdata/calc_det.jsonl"))
            .iter()
            .map(|v| Detection {
                score: v["score"].as_f64().unwrap() as f32,
                bounds: std::array::from_fn(|j| v["box"][j].as_u64().unwrap() as u32),
            })
            .collect();
        (tree, compose(&texts, &icons, 1280, 800))
    }

    #[test]
    fn the_tree_names_icons_and_finds_the_window_on_wayland() {
        let (tree, els) = calc();
        let unnamed = |l: &[Element]| l.iter().filter(|e| e.role == "icon").count();
        let before = unnamed(&els);
        let merged = merge_tree(&tree, els);
        let find = |n: &str| {
            merged
                .iter()
                .find(|e| e.name == n)
                .unwrap_or_else(|| panic!("no {n}"))
        };
        // the Undo icon has no text on screen; the tree names it and the offset puts it on the real toolbar (screen y about 96..132)
        let undo = find("Undo");
        assert_eq!(undo.role, "button");
        assert!((90..140).contains(&undo.bounds[1]), "{:?}", undo.bounds);
        let win = merged.iter().find(|e| e.role == "window").unwrap();
        assert_eq!(win.name, "Untitled 1 — LibreOffice Calc");
        assert_eq!(
            (win.role.as_str(), win.state.as_str(), win.region.as_str()),
            ("window", "active", "windows")
        );
        assert!(merged
            .iter()
            .all(|e| !e.state.contains("showing") && !e.state.contains("enabled")));
        assert!(
            unnamed(&merged) < before,
            "{} icons before, {} after",
            before,
            unnamed(&merged)
        );
    }
}
