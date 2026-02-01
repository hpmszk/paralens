//! Behavior engine: rule evaluation and signal emission (Purpose §11–12).

mod rules;
mod signal;
mod window;

pub use rules::{RuleConfig, evaluate_rules, rule_config_from_metadata};
pub use signal::{BehaviorSignal, SIGNALS_BEHAVIOR_TOPIC};
pub use window::SlidingWindow;
