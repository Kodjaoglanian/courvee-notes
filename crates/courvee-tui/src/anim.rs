use std::f64::consts::TAU;
use std::time::{Duration, Instant};

pub const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
pub const PULSE_BARS: &[&str] = &["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█", "▇", "▆", "▅", "▄", "▃", "▂"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub level: ToastLevel,
    pub created_at: Instant,
    pub duration: Duration,
}

impl Toast {
    pub fn new(message: impl Into<String>, level: ToastLevel) -> Self {
        Self {
            message: message.into(),
            level,
            created_at: Instant::now(),
            duration: Duration::from_millis(3200),
        }
    }

    pub fn is_expired(&self) -> bool {
        self.created_at.elapsed() >= self.duration
    }

    /// Normalized 0..=1 slide-in/fade-out progress for smooth toast motion.
    pub fn slide_progress(&self) -> f32 {
        let elapsed = self.created_at.elapsed().as_secs_f32();
        let total = self.duration.as_secs_f32();
        if elapsed < 0.22 {
            ease_out_cubic(elapsed / 0.22)
        } else if elapsed > total - 0.35 {
            ease_out_cubic(((total - elapsed) / 0.35).max(0.0))
        } else {
            1.0
        }
    }
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[derive(Debug, Clone)]
pub struct GraphNodePos {
    pub rel_path: String,
    pub label: String,
    pub hop: u8, // 0 = center, 1 = direct, 2 = secondary
    pub x: f64,
    pub y: f64,
    pub target_x: f64,
    pub target_y: f64,
}

#[derive(Debug, Clone)]
pub struct AnimState {
    pub tick: u64,
    pub tab_transition: f32,
    pub scroll_current: f32,
    pub scroll_target: f32,
    pub toasts: Vec<Toast>,
    pub graph_nodes: Vec<GraphNodePos>,
    pub graph_edges: Vec<(usize, usize)>,
}

impl Default for AnimState {
    fn default() -> Self {
        Self {
            tick: 0,
            tab_transition: 0.0,
            scroll_current: 0.0,
            scroll_target: 0.0,
            toasts: Vec::new(),
            graph_nodes: Vec::new(),
            graph_edges: Vec::new(),
        }
    }
}

impl AnimState {
    pub fn step(&mut self, animations_enabled: bool) {
        self.tick = self.tick.wrapping_add(1);

        if animations_enabled {
            self.tab_transition = (self.tab_transition + 0.14).min(1.0);
            self.scroll_current += (self.scroll_target - self.scroll_current) * 0.32;
            if (self.scroll_target - self.scroll_current).abs() < 0.08 {
                self.scroll_current = self.scroll_target;
            }
            // Spring physics for 2D knowledge graph nodes
            for node in &mut self.graph_nodes {
                node.x += (node.target_x - node.x) * 0.14;
                node.y += (node.target_y - node.y) * 0.14;
            }
        } else {
            self.tab_transition = 1.0;
            self.scroll_current = self.scroll_target;
            for node in &mut self.graph_nodes {
                node.x = node.target_x;
                node.y = node.target_y;
            }
        }

        self.toasts.retain(|t| !t.is_expired());
    }

    pub fn trigger_tab_transition(&mut self) {
        self.tab_transition = 0.0;
    }

    pub fn push_toast(&mut self, msg: impl Into<String>, level: ToastLevel) {
        self.toasts.push(Toast::new(msg, level));
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    /// Smooth sine pulse in 0.0..=1.0 for subtle glowing borders & status badges.
    pub fn pulse(&self) -> f32 {
        let phase = (self.tick as f32 * 0.07).sin();
        (phase + 1.0) * 0.5
    }

    pub fn spinner(&self) -> &'static str {
        SPINNER_FRAMES[(self.tick as usize / 3) % SPINNER_FRAMES.len()]
    }

    pub fn pulse_bar(&self) -> &'static str {
        PULSE_BARS[(self.tick as usize / 2) % PULSE_BARS.len()]
    }

    /// Compute radial target layout for the local knowledge graph centered on `center_path`.
    pub fn rebuild_graph_layout(
        &mut self,
        center_path: &str,
        center_label: &str,
        neighbors: &[(String, String, u8)], // (rel_path, label, hop)
        edges_by_path: &[(String, String)],
    ) {
        let mut nodes = Vec::with_capacity(neighbors.len() + 1);
        nodes.push(GraphNodePos {
            rel_path: center_path.to_string(),
            label: center_label.to_string(),
            hop: 0,
            x: 0.0,
            y: 0.0,
            target_x: 0.0,
            target_y: 0.0,
        });

        let hop1: Vec<_> = neighbors.iter().filter(|n| n.2 == 1).collect();
        let hop2: Vec<_> = neighbors.iter().filter(|n| n.2 == 2).collect();

        for (i, (p, lbl, _)) in hop1.iter().enumerate() {
            let angle = (i as f64 / hop1.len().max(1) as f64) * TAU;
            let r = 46.0;
            nodes.push(GraphNodePos {
                rel_path: p.clone(),
                label: lbl.clone(),
                hop: 1,
                x: 0.0,
                y: 0.0,
                target_x: angle.cos() * r,
                target_y: angle.sin() * (r * 0.72),
            });
        }

        for (i, (p, lbl, _)) in hop2.iter().enumerate() {
            let angle = (i as f64 / hop2.len().max(1) as f64) * TAU + 0.35;
            let r = 82.0;
            nodes.push(GraphNodePos {
                rel_path: p.clone(),
                label: lbl.clone(),
                hop: 2,
                x: 0.0,
                y: 0.0,
                target_x: angle.cos() * r,
                target_y: angle.sin() * (r * 0.72),
            });
        }

        let mut edges = Vec::new();
        for (src, dst) in edges_by_path {
            if let (Some(si), Some(di)) = (
                nodes.iter().position(|n| &n.rel_path == src),
                nodes.iter().position(|n| &n.rel_path == dst),
            ) {
                edges.push((si, di));
            }
        }

        self.graph_nodes = nodes;
        self.graph_edges = edges;
    }
}
