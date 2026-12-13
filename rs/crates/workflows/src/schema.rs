use super::Step;

/// A step in the API document is one of the kinds, each a flat object that also has `id` and `needs`: written out, because deriving
/// it from the flattened pair gives an `allOf` over a `oneOf` that client generators cannot read. The wire form is the same.
impl utoipa::PartialSchema for Step {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        use utoipa::openapi::{
            ObjectBuilder, OneOfBuilder, RefOr, Type,
            schema::{ArrayBuilder, Schema, SchemaType},
        };
        let text = || ObjectBuilder::new().schema_type(SchemaType::new(Type::String));
        let variant = |kind: &str, description: &str, fields: &[&str]| {
            let mut object = ObjectBuilder::new()
                .schema_type(SchemaType::new(Type::Object))
                .description(Some(description))
                .property(
                    "id",
                    text().description(Some(
                        "Letters, digits, `_` and `-`; unique in the workflow.",
                    )),
                )
                .required("id")
                .property(
                    "needs",
                    ArrayBuilder::new()
                        .items(text())
                        .description(Some("The ids of the steps that must have succeeded first.")),
                )
                .property("kind", text().enum_values(Some([kind])))
                .required("kind");
            for field in fields {
                object = object.property(*field, text()).required(*field);
            }
            RefOr::T(Schema::Object(object.build()))
        };
        RefOr::T(Schema::OneOf(
            OneOfBuilder::new()
                .item(variant(
                    "agent",
                    "An agent answers the prompt. The prompt may use `{{ input.x }}` and `{{ steps.<id>.output }}`.",
                    &["agent_id", "prompt"],
                ))
                .item(variant(
                    "approval",
                    "A person decides before anything after it runs. The message may use what a prompt may.",
                    &["message"],
                ))
                .build(),
        ))
    }
}

impl utoipa::ToSchema for Step {}
