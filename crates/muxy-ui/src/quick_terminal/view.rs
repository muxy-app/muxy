use crate::tr;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessibilityRole {
    Group,
    Status,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessibilityNode {
    pub identifier: &'static str,
    pub role: AccessibilityRole,
    pub label: String,
    pub value: String,
}

pub fn bridge_accessibility_model(status: &str) -> [AccessibilityNode; 2] {
    [
        AccessibilityNode {
            identifier: "quick-terminal",
            role: AccessibilityRole::Group,
            label: tr!("Quick Terminal").to_string(),
            value: String::new(),
        },
        AccessibilityNode {
            identifier: "quick-terminal-status",
            role: AccessibilityRole::Status,
            label: tr!("Quick Terminal status").to_string(),
            value: status.to_owned(),
        },
    ]
}
