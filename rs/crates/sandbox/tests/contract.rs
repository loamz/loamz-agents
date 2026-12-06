use loamz_sandbox::api;

#[test]
#[allow(clippy::unwrap_used)]
fn generated_contract_is_committed_with_a_bearer_requirement() {
    let generated = api::yaml().unwrap();
    assert!(
        generated == api::COMMITTED,
        "regenerate specs/sandbox/v1/openapi.yaml with loamz-sandbox openapi"
    );
    assert!(generated.contains("sandboxBearer"));
    assert!(generated.contains("application/problem+json"));
    assert!(generated.contains("/v1/sessions/{id}/exec:"));
}
