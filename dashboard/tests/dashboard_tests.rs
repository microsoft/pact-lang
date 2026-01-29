//! Dashboard event handling and state tests.

use dashboard::{DashboardState, HadlDashboard, LogEntry, LogEntryType};
use petgraph::graph::NodeIndex;
use types::{RuntimeEvent, Value};

mod event_handling {
    use super::*;

    #[test]
    fn handle_started() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::Started);
        
        assert!(!dashboard.state().log_entries.is_empty());
    }

    #[test]
    fn handle_node_entered() {
        let mut dashboard = HadlDashboard::new();
        let node = NodeIndex::new(5);
        dashboard.handle_event(RuntimeEvent::NodeEntered(node));
        
        assert_eq!(dashboard.state().current_node, Some(node));
        assert!(!dashboard.state().log_entries.is_empty());
    }

    #[test]
    fn handle_user_prompt() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::UserPrompt("Enter name:".to_string()));
        
        assert_eq!(dashboard.state().prompt, Some("Enter name:".to_string()));
        assert!(dashboard.state().input.is_empty());
    }

    #[test]
    fn handle_user_input() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::UserPrompt("Question?".to_string()));
        dashboard.handle_event(RuntimeEvent::UserInput(Value::string("Alice")));
        
        // Prompt should be cleared after input
        assert!(dashboard.state().prompt.is_none());
        assert!(!dashboard.state().log_entries.is_empty());
    }

    #[test]
    fn handle_tool_executing() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::ToolExecuting("Running search".to_string()));
        
        assert!(!dashboard.state().log_entries.is_empty());
    }

    #[test]
    fn handle_tool_complete() {
        let mut dashboard = HadlDashboard::new();
        let result = Value::object([
            ("status".to_string(), Value::string("success")),
        ].into_iter().collect());
        
        dashboard.handle_event(RuntimeEvent::ToolComplete(result));
        
        assert!(!dashboard.state().log_entries.is_empty());
    }

    #[test]
    fn handle_reasoning_delta() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::ReasoningDelta("Thinking...".to_string()));
        dashboard.handle_event(RuntimeEvent::ReasoningDelta(" more".to_string()));
        
        assert_eq!(dashboard.state().current_reasoning, "Thinking... more");
    }

    #[test]
    fn handle_reasoning_complete() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::ReasoningDelta("partial".to_string()));
        dashboard.handle_event(RuntimeEvent::Reasoning("complete thought".to_string()));
        
        // Buffered reasoning should be flushed
        assert!(dashboard.state().current_reasoning.is_empty());
        // Should have 2 log entries: flushed delta and complete
        assert_eq!(dashboard.state().log_entries.len(), 2);
    }

    #[test]
    fn handle_completed() {
        let mut dashboard = HadlDashboard::new();
        let result = Value::string("final result");
        dashboard.handle_event(RuntimeEvent::Completed(result));
        
        assert!(dashboard.state().completed);
        assert!(!dashboard.state().log_entries.is_empty());
    }

    #[test]
    fn handle_error() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::Error("Something went wrong".to_string()));
        
        assert_eq!(dashboard.state().error, Some("Something went wrong".to_string()));
        assert!(!dashboard.state().log_entries.is_empty());
    }
}

mod state_queries {
    use super::*;

    #[test]
    fn is_completed_false_initially() {
        let dashboard = HadlDashboard::new();
        assert!(!dashboard.is_completed());
    }

    #[test]
    fn is_completed_after_event() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::Completed(Value::null()));
        assert!(dashboard.is_completed());
    }

    #[test]
    fn needs_input_false_initially() {
        let dashboard = HadlDashboard::new();
        assert!(!dashboard.needs_input());
    }

    #[test]
    fn needs_input_after_prompt() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::UserPrompt("Question?".to_string()));
        assert!(dashboard.needs_input());
    }

    #[test]
    fn needs_input_false_after_input() {
        let mut dashboard = HadlDashboard::new();
        dashboard.handle_event(RuntimeEvent::UserPrompt("Question?".to_string()));
        dashboard.handle_event(RuntimeEvent::UserInput(Value::string("Answer")));
        assert!(!dashboard.needs_input());
    }
}

mod input_buffer {
    use super::*;

    #[test]
    fn push_char() {
        let mut dashboard = HadlDashboard::new();
        dashboard.push_char('a');
        dashboard.push_char('b');
        dashboard.push_char('c');
        
        assert_eq!(dashboard.state().input, "abc");
    }

    #[test]
    fn pop_char() {
        let mut dashboard = HadlDashboard::new();
        dashboard.push_char('a');
        dashboard.push_char('b');
        dashboard.pop_char();
        
        assert_eq!(dashboard.state().input, "a");
    }

    #[test]
    fn pop_char_empty() {
        let mut dashboard = HadlDashboard::new();
        dashboard.pop_char(); // Should not panic
        assert!(dashboard.state().input.is_empty());
    }

    #[test]
    fn take_input() {
        let mut dashboard = HadlDashboard::new();
        dashboard.push_char('h');
        dashboard.push_char('i');
        
        let taken = dashboard.take_input();
        assert_eq!(taken, "hi");
        assert!(dashboard.state().input.is_empty());
    }

    #[test]
    fn clear_input() {
        let mut dashboard = HadlDashboard::new();
        dashboard.push_char('t');
        dashboard.push_char('e');
        dashboard.push_char('s');
        dashboard.push_char('t');
        
        dashboard.clear_input();
        assert!(dashboard.state().input.is_empty());
    }
}

mod log_entries {
    use super::*;

    #[test]
    fn log_entry_color() {
        let system = LogEntry::new(LogEntryType::System, "msg".to_string());
        let error = LogEntry::new(LogEntryType::Error, "msg".to_string());
        
        // Different types should have different colors
        assert_ne!(system.color(), error.color());
    }

    #[test]
    fn log_entry_prefix() {
        let node = LogEntry::new(LogEntryType::Node, "msg".to_string());
        let error = LogEntry::new(LogEntryType::Error, "msg".to_string());
        
        assert_eq!(node.prefix(), "[Node] ");
        assert_eq!(error.prefix(), "[Error] ");
    }

    #[test]
    fn log_monotonicity() {
        let mut dashboard = HadlDashboard::new();
        
        // Track log size after each event
        let events = vec![
            RuntimeEvent::Started,
            RuntimeEvent::NodeEntered(NodeIndex::new(0)),
            RuntimeEvent::ToolExecuting("test".to_string()),
            RuntimeEvent::Error("error".to_string()),
        ];
        
        let mut prev_len = dashboard.state().log_entries.len();
        for event in events {
            dashboard.handle_event(event);
            let new_len = dashboard.state().log_entries.len();
            assert!(new_len >= prev_len, "Log entries should never shrink");
            prev_len = new_len;
        }
    }
}
