// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Reads the AT-SPI accessibility tree of the running Linux desktop into [`kilat_ocr::tree::AtTree`]. Only what is on
//! screen is kept, and a read is capped in nodes and in time, because a spreadsheet or a browser page can hold tens of
//! thousands of objects.

#[cfg(target_os = "linux")]
mod linux {
    use std::time::{Duration, Instant};

    use atspi::connection::AccessibilityConnection;
    use atspi::proxy::accessible::{AccessibleProxy, ObjectRefExt};
    use atspi::proxy::component::ComponentProxy;
    use atspi::proxy::text::TextProxy;
    use atspi::{CoordType, Interface, State};
    use kilat_ocr::tree::{AtNode, AtTree, TreeSource};

    /// Per application; a whole LibreOffice window is about 250.
    const MAX_NODES_PER_APP: usize = 700;
    const BUDGET: Duration = Duration::from_millis(1200);
    const APP_BUDGET: Duration = Duration::from_millis(500);
    /// A table or list with more children than this is summarised by its first rows only.
    const MAX_ROWS: usize = 40;
    const MAX_TEXT: i32 = 200;

    pub struct Atspi;

    impl TreeSource for Atspi {
        fn read(&self) -> Option<AtTree> {
            // A runtime of its own on its own thread: the caller may already be inside one.
            std::thread::scope(|s| {
                s.spawn(|| {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .ok()?;
                    rt.block_on(async {
                        tokio::time::timeout(BUDGET * 2, read_tree())
                            .await
                            .ok()?
                            .ok()
                    })
                })
                .join()
                .ok()
                .flatten()
            })
        }
    }

    type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

    async fn read_tree() -> Res<AtTree> {
        let conn = AccessibilityConnection::new().await?;
        let root = conn.root_accessible_on_registry().await?;
        let started = Instant::now();
        let mut tree = AtTree::default();
        for app in root.get_children().await? {
            if started.elapsed() > BUDGET {
                break;
            }
            // One slow application (LibreOffice loading, say) must not cost the whole read: it keeps what it gave so far.
            let mut budget = MAX_NODES_PER_APP;
            let _ = tokio::time::timeout(
                APP_BUDGET,
                walk_app(&conn, app, &mut tree, &mut budget, started),
            )
            .await;
        }
        Ok(tree)
    }

    async fn walk_app(
        conn: &AccessibilityConnection,
        app: atspi::ObjectRefOwned,
        tree: &mut AtTree,
        budget: &mut usize,
        started: Instant,
    ) {
        let Ok(app) = app.as_accessible_proxy(conn.connection()).await else {
            return;
        };
        let Ok(frames) = app.get_children().await else {
            return;
        };
        for frame in frames {
            let Ok(frame) = frame.into_accessible_proxy(conn.connection()).await else {
                continue;
            };
            if *budget == 0 || started.elapsed() > BUDGET {
                return;
            }
            walk(conn, frame, tree, budget, started).await;
        }
    }

    async fn walk(
        conn: &AccessibilityConnection,
        frame: AccessibleProxy<'_>,
        tree: &mut AtTree,
        budget: &mut usize,
        started: Instant,
    ) {
        let top = tree.nodes.len();
        let mut stack = vec![(frame, true)];
        while let Some((node, is_frame)) = stack.pop() {
            if *budget == 0 || started.elapsed() > BUDGET {
                return;
            }
            let Some(at) = describe(&node, top).await else {
                continue;
            };
            if !at.states.iter().any(|s| s == "showing") {
                continue;
            }
            let role = at.role.clone();
            let mut at = at;
            at.top = top;
            if is_frame {
                at.top = tree.nodes.len();
            }
            *budget -= 1;
            tree.nodes.push(at);
            let Ok(kids) = node.get_children().await else {
                continue;
            };
            let limit = if matches!(role.as_str(), "table" | "tree table" | "list" | "tree") {
                MAX_ROWS
            } else {
                kids.len()
            };
            for k in kids.into_iter().take(limit).rev() {
                if let Ok(p) = k.into_accessible_proxy(conn.connection()).await {
                    stack.push((p, false));
                }
            }
        }
    }

    async fn describe(node: &AccessibleProxy<'_>, top: usize) -> Option<AtNode> {
        let (name, role, state, ifaces) = tokio::join!(
            node.name(),
            node.get_role(),
            node.get_state(),
            node.get_interfaces()
        );
        let (name, role, state, ifaces) = (name.ok()?, role.ok()?, state.ok()?, ifaces.ok()?);
        let mut states = Vec::new();
        for (flag, word) in [
            (State::Showing, "showing"),
            (State::Focused, "focused"),
            (State::Active, "active"),
            (State::Selected, "selected"),
            (State::Checked, "checked"),
            (State::Editable, "editable"),
            (State::Modal, "modal"),
            (State::Expanded, "expanded"),
        ] {
            if state.contains(flag) {
                states.push(word.to_string());
            }
        }
        if !state.contains(State::Enabled) && !state.contains(State::Sensitive) {
            states.push("disabled".into());
        }
        let (mut rect, mut screen) = ([0; 4], [0; 4]);
        if ifaces.contains(Interface::Component) {
            let comp = ComponentProxy::builder(node.inner().connection())
                .destination(node.inner().destination().to_owned())
                .ok()?
                .path(node.inner().path().to_owned())
                .ok()?
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
                .ok()?;
            let (w, s) = tokio::join!(
                comp.get_extents(CoordType::Window),
                comp.get_extents(CoordType::Screen)
            );
            if let Ok((x, y, w, h)) = w {
                rect = [x, y, w, h];
            }
            if let Ok((x, y, w, h)) = s {
                screen = [x, y, w, h];
            }
        }
        let mut value = String::new();
        if ifaces.contains(Interface::Text) && !matches!(role.name(), "password text") {
            if let Ok(text) = TextProxy::builder(node.inner().connection())
                .destination(node.inner().destination().to_owned())
                .ok()?
                .path(node.inner().path().to_owned())
                .ok()?
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
            {
                let n = text.character_count().await.unwrap_or(0).min(MAX_TEXT);
                if n > 0 {
                    value = text.get_text(0, n).await.unwrap_or_default();
                }
            }
        }
        Some(AtNode {
            role: role.name().to_string(),
            name,
            value,
            states,
            rect,
            screen,
            top,
        })
    }
}

#[cfg(target_os = "linux")]
pub use linux::Atspi;
