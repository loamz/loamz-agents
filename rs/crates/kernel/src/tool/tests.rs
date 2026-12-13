use std::{sync::Arc, time::Duration};

use serde_json::{Value, json};

use super::*;
use crate::{Standing, ToolCall};

struct UnresponsiveTool(Rules);

#[async_trait]
impl Tool for UnresponsiveTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "example".into(),
            description: "Example tool".into(),
            parameters: json!({}),
        }
    }

    fn rules(&self) -> Rules {
        self.0
    }

    async fn call(&self, _: &str, _: Value) -> Result<Answer, ToolError> {
        Err(ToolError::NoAnswer)
    }
}

fn registry(rules: Rules, identity: &str) -> ToolRegistry {
    ToolRegistry::new(&[Arc::new(UnresponsiveTool(rules))], identity)
}

fn call() -> ToolCall {
    ToolCall {
        id: "call-1".into(),
        name: "example".into(),
        arguments: json!({"value": 42}),
    }
}

#[test]
fn changing_identity_invalidates_approval_but_preserves_the_operation() {
    let original = registry(Rules::default(), "alice");
    let mut operation = original.plan_call(call(), true);
    assert_eq!(operation.standing, Standing::Approval);
    operation.standing = Standing::Approved;
    assert!(original.renew_approval_if_changed(&operation).is_none());

    let replacement = registry(Rules::default(), "bob");
    let Some(changed) = replacement.renew_approval_if_changed(&operation) else {
        panic!("the new identity needs approval");
    };
    assert_eq!(changed.standing, Standing::Approval);
    assert_ne!(changed.tool_hash, operation.tool_hash);
    assert_eq!(changed.id, operation.id);
    assert_eq!(changed.call, operation.call);
}

#[tokio::test]
async fn an_unanswered_read_fails_but_an_unanswered_write_requires_recovery() {
    let reads = registry(Rules::READ, "alice");
    let read = reads.plan_call(call(), true);
    assert_eq!(read.standing, Standing::Asked);
    let result = reads.execute_batch(&[read], Duration::from_secs(1)).await;
    assert!(matches!(result.as_deref(), Some([answer]) if answer.failed));

    let writes = registry(Rules::default(), "alice");
    let write = writes.plan_call(call(), false);
    let result = writes.execute_batch(&[write], Duration::from_secs(1)).await;
    assert!(result.is_none());
}
