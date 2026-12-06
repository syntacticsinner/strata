//! Graph representation and traversal.
//!
//! This is the first increment of roadmap item 1.6's call/dependency graph.
//! It provides:
//!
//! - Graph representation (nodes and directed edges)
//! - Basic graph traversal queries (neighbors, reachability, paths)
//! - Support for multiple graph types (call graph, dependency graph)

use std::collections::{HashMap, HashSet, VecDeque};

/// A directed graph with labeled nodes and edges.
#[derive(Debug, Clone, Default)]
pub struct Graph {
    /// Nodes in the graph.
    nodes: HashSet<String>,
    /// Adjacency list: node -> set of neighbors (edges from node to neighbor).
    edges: HashMap<String, HashSet<String>>,
}

impl Graph {
    /// Create a new empty graph.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a node to the graph.
    pub fn add_node(&mut self, node: String) {
        self.nodes.insert(node);
    }

    /// Add a directed edge from `from` to `to`.
    pub fn add_edge(&mut self, from: String, to: String) {
        self.nodes.insert(from.clone());
        self.nodes.insert(to.clone());
        self.edges.entry(from).or_default().insert(to);
    }

    /// Get all nodes in the graph.
    pub fn nodes(&self) -> &HashSet<String> {
        &self.nodes
    }

    /// Get all neighbors of a node (nodes this node has edges to).
    pub fn neighbors(&self, node: &str) -> Option<&HashSet<String>> {
        self.edges.get(node)
    }

    /// Get all incoming edges to a node (nodes that have edges to this node).
    pub fn incoming(&self, node: &str) -> HashSet<String> {
        self.edges
            .iter()
            .filter(|(_, neighbors)| neighbors.contains(node))
            .map(|(from, _)| from.clone())
            .collect()
    }

    /// Check if a node exists in the graph.
    pub fn contains_node(&self, node: &str) -> bool {
        self.nodes.contains(node)
    }

    /// Check if an edge exists from `from` to `to`.
    pub fn has_edge(&self, from: &str, to: &str) -> bool {
        self.edges
            .get(from)
            .map(|neighbors| neighbors.contains(to))
            .unwrap_or(false)
    }

    /// Find all nodes reachable from a start node (BFS).
    pub fn reachable_from(&self, start: &str) -> HashSet<String> {
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();

        if self.contains_node(start) {
            queue.push_back(start.to_string());
            visited.insert(start.to_string());
        }

        while let Some(node) = queue.pop_front() {
            if let Some(neighbors) = self.neighbors(&node) {
                for neighbor in neighbors {
                    if visited.insert(neighbor.clone()) {
                        queue.push_back(neighbor.clone());
                    }
                }
            }
        }

        visited
    }

    /// Find all nodes that can reach a target node (reverse BFS).
    pub fn can_reach(&self, target: &str) -> HashSet<String> {
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();

        if self.contains_node(target) {
            queue.push_back(target.to_string());
            visited.insert(target.to_string());
        }

        while let Some(node) = queue.pop_front() {
            for incoming in self.incoming(&node) {
                if visited.insert(incoming.clone()) {
                    queue.push_back(incoming);
                }
            }
        }

        visited
    }

    /// Find a shortest path from `from` to `to` (BFS), if one exists.
    pub fn shortest_path(&self, from: &str, to: &str) -> Option<Vec<String>> {
        if !self.contains_node(from) || !self.contains_node(to) {
            return None;
        }

        if from == to {
            return Some(vec![from.to_string()]);
        }

        let mut visited: HashMap<String, String> = HashMap::new();
        let mut queue = VecDeque::new();
        queue.push_back(from.to_string());
        visited.insert(from.to_string(), String::new());

        while let Some(node) = queue.pop_front() {
            if let Some(neighbors) = self.neighbors(&node) {
                for neighbor in neighbors {
                    if !visited.contains_key(neighbor) {
                        visited.insert(neighbor.clone(), node.clone());
                        if neighbor == to {
                            // Reconstruct path
                            let mut path = vec![to.to_string()];
                            let mut current = node;
                            while !current.is_empty() {
                                path.push(current.clone());
                                current = visited.get(&current).unwrap().clone();
                            }
                            path.reverse();
                            return Some(path);
                        }
                        queue.push_back(neighbor.clone());
                    }
                }
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_nodes_and_edges() {
        let mut g = Graph::new();
        g.add_node("a".to_string());
        g.add_node("b".to_string());
        g.add_edge("a".to_string(), "b".to_string());

        assert!(g.contains_node("a"));
        assert!(g.contains_node("b"));
        assert!(g.has_edge("a", "b"));
        assert!(!g.has_edge("b", "a"));
    }

    #[test]
    fn finds_neighbors() {
        let mut g = Graph::new();
        g.add_edge("a".to_string(), "b".to_string());
        g.add_edge("a".to_string(), "c".to_string());

        let neighbors = g.neighbors("a").unwrap();
        assert_eq!(neighbors.len(), 2);
        assert!(neighbors.contains("b"));
        assert!(neighbors.contains("c"));
    }

    #[test]
    fn finds_incoming_edges() {
        let mut g = Graph::new();
        g.add_edge("a".to_string(), "c".to_string());
        g.add_edge("b".to_string(), "c".to_string());

        let incoming = g.incoming("c");
        assert_eq!(incoming.len(), 2);
        assert!(incoming.contains("a"));
        assert!(incoming.contains("b"));
    }

    #[test]
    fn finds_reachable_nodes() {
        let mut g = Graph::new();
        g.add_edge("a".to_string(), "b".to_string());
        g.add_edge("b".to_string(), "c".to_string());
        g.add_edge("c".to_string(), "d".to_string());

        let reachable = g.reachable_from("a");
        assert_eq!(reachable.len(), 4);
        assert!(reachable.contains("a"));
        assert!(reachable.contains("b"));
        assert!(reachable.contains("c"));
        assert!(reachable.contains("d"));
    }

    #[test]
    fn finds_nodes_that_can_reach() {
        let mut g = Graph::new();
        g.add_edge("a".to_string(), "b".to_string());
        g.add_edge("b".to_string(), "c".to_string());
        g.add_edge("c".to_string(), "d".to_string());

        let can_reach = g.can_reach("d");
        assert_eq!(can_reach.len(), 4);
        assert!(can_reach.contains("a"));
        assert!(can_reach.contains("b"));
        assert!(can_reach.contains("c"));
        assert!(can_reach.contains("d"));
    }

    #[test]
    fn finds_shortest_path() {
        let mut g = Graph::new();
        g.add_edge("a".to_string(), "b".to_string());
        g.add_edge("a".to_string(), "c".to_string());
        g.add_edge("b".to_string(), "d".to_string());
        g.add_edge("c".to_string(), "d".to_string());

        let path = g.shortest_path("a", "d").unwrap();
        assert_eq!(path.len(), 3);
        assert_eq!(path[0], "a");
        assert_eq!(path[2], "d");
        // Either a->b->d or a->c->d is valid
        assert!(path[1] == "b" || path[1] == "c");
    }

    #[test]
    fn returns_none_for_nonexistent_path() {
        let mut g = Graph::new();
        g.add_edge("a".to_string(), "b".to_string());

        assert!(g.shortest_path("a", "c").is_none());
    }
}
