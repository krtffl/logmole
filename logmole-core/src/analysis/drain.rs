//! Drain algorithm for log template extraction.
//!
//! Based on He et al. 2017 "Drain: An Online Log Parsing Approach with Fixed Depth Tree".
//! Extracts recurring patterns by replacing variable tokens with `<*>` wildcards.

use std::collections::HashMap;

/// A log template extracted by the Drain algorithm.
#[derive(Debug, Clone)]
pub struct Template {
    /// Unique identifier (sequential).
    pub id: u32,
    /// The template tokens (variable parts replaced with `<*>`).
    pub tokens: Vec<String>,
    /// Number of log lines matching this template.
    pub count: u64,
}

impl Template {
    /// Render the template as a human-readable string.
    pub fn pattern(&self) -> String {
        self.tokens.join(" ")
    }
}

/// Drain-based log template extractor.
pub struct DrainTree {
    /// Depth of the prefix tree (default: 4). Reserved for full trie implementation.
    #[allow(dead_code)]
    depth: usize,
    /// Jaccard similarity threshold for merging (default: 0.5).
    similarity_threshold: f64,
    /// Maximum clusters to track.
    max_clusters: usize,
    /// All known templates, keyed by ID.
    templates: HashMap<u32, Template>,
    /// Prefix tree: length -> first_token -> list of template IDs.
    tree: HashMap<usize, HashMap<String, Vec<u32>>>,
    /// Next template ID.
    next_id: u32,
}

impl DrainTree {
    pub fn new(depth: usize, similarity_threshold: f64, max_clusters: usize) -> Self {
        Self {
            depth,
            similarity_threshold,
            max_clusters,
            templates: HashMap::new(),
            tree: HashMap::new(),
            next_id: 1,
        }
    }

    /// Create with default parameters (depth=4, similarity=0.5, max=1000).
    pub fn default_params() -> Self {
        Self::new(4, 0.5, 1000)
    }

    /// Process a log message and return the matching template ID.
    /// Creates a new template if no match is found.
    pub fn process(&mut self, message: &str) -> u32 {
        let tokens: Vec<&str> = message.split_whitespace().collect();
        if tokens.is_empty() {
            return 0;
        }

        let token_len = tokens.len();

        // Look up candidates by length and prefix tokens
        let candidates = self.find_candidates(&tokens);

        // Find best matching template
        if let Some(template_id) = self.find_best_match(&tokens, &candidates) {
            // Update the template: increment count and merge tokens
            if let Some(template) = self.templates.get_mut(&template_id) {
                template.count += 1;
                // Merge: replace differing tokens with <*>
                for (i, token) in tokens.iter().enumerate() {
                    if i < template.tokens.len()
                        && template.tokens[i] != "<*>"
                        && template.tokens[i] != *token
                    {
                        template.tokens[i] = "<*>".to_string();
                    }
                }
            }
            return template_id;
        }

        // No match found — create a new template
        if self.templates.len() >= self.max_clusters {
            return 0; // At capacity
        }

        let id = self.next_id;
        self.next_id += 1;

        let template_tokens: Vec<String> = tokens.iter().map(|t| (*t).to_string()).collect();

        // Insert into prefix tree
        let first_token = if token_len > 0 {
            prefix_key(tokens[0])
        } else {
            "<empty>".to_string()
        };

        self.tree
            .entry(token_len)
            .or_default()
            .entry(first_token)
            .or_default()
            .push(id);

        self.templates.insert(
            id,
            Template {
                id,
                tokens: template_tokens,
                count: 1,
            },
        );

        id
    }

    /// Get all templates sorted by count (descending).
    pub fn templates_sorted(&self) -> Vec<&Template> {
        let mut templates: Vec<&Template> = self.templates.values().collect();
        templates.sort_by(|a, b| b.count.cmp(&a.count));
        templates
    }

    /// Get a template by ID.
    pub fn get_template(&self, id: u32) -> Option<&Template> {
        self.templates.get(&id)
    }

    /// Total number of templates.
    pub fn template_count(&self) -> usize {
        self.templates.len()
    }

    /// Check if a template ID was created after a given ID threshold
    /// (used for novel pattern detection).
    pub fn is_novel(&self, template_id: u32, baseline_max_id: u32) -> bool {
        template_id > baseline_max_id
    }

    /// Get the current max template ID (snapshot for baseline).
    pub fn max_id(&self) -> u32 {
        self.next_id.saturating_sub(1)
    }

    fn find_candidates(&self, tokens: &[&str]) -> Vec<u32> {
        let token_len = tokens.len();
        let length_group = match self.tree.get(&token_len) {
            Some(g) => g,
            None => return Vec::new(),
        };

        // Try exact first token match
        let first_key = prefix_key(tokens[0]);
        if let Some(ids) = length_group.get(&first_key) {
            return ids.clone();
        }

        // Try wildcard group
        if let Some(ids) = length_group.get("<*>") {
            return ids.clone();
        }

        Vec::new()
    }

    fn find_best_match(&self, tokens: &[&str], candidates: &[u32]) -> Option<u32> {
        let mut best_id = None;
        let mut best_sim = 0.0_f64;

        for &candidate_id in candidates {
            if let Some(template) = self.templates.get(&candidate_id) {
                let sim = self.similarity(tokens, &template.tokens);
                if sim >= self.similarity_threshold && sim > best_sim {
                    best_sim = sim;
                    best_id = Some(candidate_id);
                }
            }
        }

        best_id
    }

    /// Token-level similarity: fraction of matching tokens (excluding wildcards).
    fn similarity(&self, tokens: &[&str], template: &[String]) -> f64 {
        if tokens.len() != template.len() {
            return 0.0;
        }

        let total = tokens.len();
        if total == 0 {
            return 1.0;
        }

        let matching = tokens
            .iter()
            .zip(template.iter())
            .filter(|(tok, tmpl)| tmpl.as_str() == "<*>" || **tok == tmpl.as_str())
            .count();

        matching as f64 / total as f64
    }
}

/// Normalize the prefix key: digits become `<*>` (numbers are variable).
fn prefix_key(token: &str) -> String {
    if token
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
    {
        "<*>".to_string()
    } else {
        token.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_template_from_similar_lines() {
        let mut drain = DrainTree::default_params();

        let id1 = drain.process("Connection from 192.168.1.1 accepted");
        let id2 = drain.process("Connection from 10.0.0.5 accepted");
        let id3 = drain.process("Connection from 172.16.0.1 accepted");

        // All should match the same template
        assert_eq!(id1, id2);
        assert_eq!(id2, id3);

        let template = drain.get_template(id1).unwrap();
        assert_eq!(template.count, 3);
        assert_eq!(template.pattern(), "Connection from <*> accepted");
    }

    #[test]
    fn different_messages_get_different_templates() {
        let mut drain = DrainTree::default_params();

        let id1 = drain.process("User login successful");
        let id2 = drain.process("Database connection failed");

        assert_ne!(id1, id2);
        assert_eq!(drain.template_count(), 2);
    }

    #[test]
    fn templates_sorted_by_count() {
        let mut drain = DrainTree::default_params();

        drain.process("Error A occurred");
        drain.process("Error A occurred");
        drain.process("Error A occurred");
        drain.process("Warning B detected");

        let sorted = drain.templates_sorted();
        assert!(sorted[0].count >= sorted[1].count);
    }

    #[test]
    fn novel_pattern_detection() {
        let mut drain = DrainTree::default_params();

        drain.process("Normal operation completed");
        drain.process("Normal operation completed");
        let baseline = drain.max_id();

        let novel_id = drain.process("Critical failure in subsystem X");
        assert!(drain.is_novel(novel_id, baseline));
    }

    #[test]
    fn empty_message() {
        let mut drain = DrainTree::default_params();
        let id = drain.process("");
        assert_eq!(id, 0);
    }

    #[test]
    fn numeric_tokens_wildcarded() {
        let mut drain = DrainTree::default_params();

        let id1 = drain.process("Request took 150 ms");
        let id2 = drain.process("Request took 3500 ms");

        assert_eq!(id1, id2);
        let template = drain.get_template(id1).unwrap();
        assert_eq!(template.pattern(), "Request took <*> ms");
    }
}
